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

"""AetherUX Application Scaffolder.

Scaffolds a clean, self-contained Aether application from apps/templates/blank
and stages native mobile harnesses (Android / iOS).
"""

import argparse
import glob
import hashlib
import importlib
import json
import os
import re
import shutil
import stat
import sys
from typing import Any

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
native_view_packages = importlib.import_module("native_view_packages")
build_common = importlib.import_module("build_common")
agent_tools_codegen = importlib.import_module("agent_tools_codegen")

# The Aether core JNI library variants (client/core/android/BUILD), keyed by
# whether the app enables scripting: the full library embeds the Boa script
# engine (`boa_scripting`), the lean one omits it. `JniSafe` loads either name.
ANDROID_CORE_LIBS: dict[bool, str] = {
    True: "libaether_client_core_shared.so",
    False: "libaether_client_core_shared_lean.so",
}
ANDROID_CORE_ABI = "arm64-v8a"

# The Aether core iOS archive variants (client/core/ios/BUILD), keyed by
# whether the app enables scripting: the full library embeds the Boa script
# engine (`boa_scripting`), the lean one omits it.
IOS_CORE_LIBS: dict[bool, str] = {
    True: "libaether_client_core_shared.a",
    False: "libaether_client_core_shared_lean.a",
}

# The Aether core macOS archive variants (client/core/macos/BUILD).
MACOS_CORE_LIBS: dict[bool, str] = {
    True: "libaether_client_core_shared.a",
    False: "libaether_client_core_shared_lean.a",
}

# Pre-compressed web sidecars that must never be staged into native mobile
# assets or resource trees (Android AAPT2 rejects `.xml.gz` files in `res/`).
_PRECOMPRESSED_SUFFIXES = (".gz", ".br")


def _purge_precompressed_files(directory: str) -> None:
  """Removes stale .gz/.br sidecar files left inside a native resource tree."""
  if not os.path.isdir(directory):
    return
  for root, _, files in os.walk(directory):
    for fname in files:
      if fname.endswith(_PRECOMPRESSED_SUFFIXES):
        try:
          os.remove(os.path.join(root, fname))
        except OSError:
          pass


def _ensure_writable(path: str) -> None:
  """Ensures `path` is user-writable before overwriting, or unlinks it if read-only."""
  if not os.path.lexists(path) or os.path.isdir(path):
    return
  try:
    mode = stat.S_IMODE(os.lstat(path).st_mode)
    if not (mode & stat.S_IWUSR):
      os.chmod(path, mode | stat.S_IWUSR)
  except OSError:
    pass
  if os.path.lexists(path) and not os.access(path, os.W_OK):
    try:
      os.unlink(path)
    except OSError:
      pass


# The quote character and other characters that must be escaped where the
# `{{APP_NAME}}` placeholder sits inside a string literal, by file extension.
_APP_NAME_ESCAPES = {
    ".json": '\\"',
    "": '\\"',  # BUILD
    ".kt": '\\"$',
    ".swift": '\\"',
    ".tsx": "\\'",
    ".dart": "\\'$",
}


def _escape_app_name(app_name: str, file_path: str) -> str:
  """`app_name` escaped for the string literal its placeholder sits in."""
  specials = _APP_NAME_ESCAPES.get(os.path.splitext(file_path)[1])
  if not specials:
    return app_name
  return "".join("\\" + c if c in specials else c for c in app_name)


def _copy_writable(src: str, dst: str) -> None:
  """Copies `src` to `dst`, replacing read-only targets and leaving `dst` user-writable."""
  _ensure_writable(dst)
  shutil.copyfile(src, dst)
  try:
    src_mode = stat.S_IMODE(os.stat(src).st_mode)
    os.chmod(dst, src_mode | stat.S_IWUSR)
  except OSError:
    pass


def _make_tree_writable(root_dir: str) -> None:
  """Recursively grants user-write permission to directories and files under `root_dir`."""
  if not os.path.isdir(root_dir):
    return
  skip_dirs = {".derivedData", ".build", "build", ".gradle"}
  try:
    root_mode = stat.S_IMODE(os.lstat(root_dir).st_mode)
    if not (root_mode & stat.S_IWUSR):
      os.chmod(root_dir, root_mode | stat.S_IWUSR)
  except OSError:
    pass
  for root, dirs, files in os.walk(root_dir):
    dirs[:] = [d for d in dirs if d not in skip_dirs]
    for d in dirs:
      dp = os.path.join(root, d)
      try:
        dm = stat.S_IMODE(os.lstat(dp).st_mode)
        if not (dm & stat.S_IWUSR):
          os.chmod(dp, dm | stat.S_IWUSR)
      except OSError:
        pass
    for f in files:
      fp = os.path.join(root, f)
      _ensure_writable(fp)


def find_project_root() -> str:
  curr = os.path.abspath(os.path.dirname(__file__))
  while curr and curr != "/":
    if (
        os.path.exists(os.path.join(curr, "aether_app_config.json"))
        or os.path.exists(os.path.join(curr, "apps"))
        or os.path.exists(os.path.join(curr, "client"))
    ):
      return curr
    parent = os.path.dirname(curr)
    if parent == curr:
      break
    curr = parent
  return os.getcwd()


def _load_stage_flutter(project_root: str):
  """Dynamically loads `client/flutter/tools/stage_flutter.py`."""
  if "stage_flutter" in sys.modules:
    return sys.modules["stage_flutter"]
  stager_path = os.path.join(
      project_root, "client", "flutter", "tools", "stage_flutter.py"
  )
  spec = importlib.util.spec_from_file_location("stage_flutter", stager_path)
  if spec is None or spec.loader is None:
    raise ImportError(f"Flutter stager not found at {stager_path}")
  module = importlib.util.module_from_spec(spec)
  sys.modules[spec.name] = module
  spec.loader.exec_module(module)
  return module


def normalize_dialect(dialect: str | None) -> str:
  """Normalizes user-supplied dialect names/extensions to canonical framework keys."""
  raw = (dialect or "").strip().lower()
  if raw in ("", "compose", "kt", "kotlin", "kts"):
    return "compose"
  if raw in ("swiftui", "swift"):
    return "swiftui"
  if raw in ("jsx", "tsx", "ts"):
    return "jsx"
  if raw in ("flutter", "dart"):
    return "flutter"
  return "compose"


def scaffold_app(
    target_dir: str,
    custom_name: str | None = None,
    force: bool = False,
    template: str = "blank",
    dialect: str = "compose",
    platform: str | None = None,
) -> bool:
  project_root = find_project_root()
  templates_root = os.environ.get("AETHER_TEMPLATES_DIR") or ""
  if not templates_root or not os.path.exists(templates_root):
    tools_dir = os.path.dirname(os.path.abspath(__file__))
    sibling_templates = os.path.abspath(os.path.join(tools_dir, "..", "templates"))
    if os.path.exists(sibling_templates):
      templates_root = sibling_templates
    else:
      templates_root = os.path.join(project_root, "apps", "templates")
  template_dir = os.path.join(templates_root, template)

  if not os.path.exists(template_dir):
    available = []
    if os.path.exists(templates_root):
      available = [
          d
          for d in os.listdir(templates_root)
          if os.path.isdir(os.path.join(templates_root, d))
      ]
    print(f"❌ [Scaffolder Error] Template '{template}' not found at: {template_dir}")
    if available:
      print(f"   Available templates: {', '.join(available)}")
    return False

  abs_target = os.path.abspath(target_dir)
  app_name = custom_name or os.path.basename(abs_target)
  dialect_clean = normalize_dialect(dialect)
  dialect_label = {
      "compose": "Compose",
      "swiftui": "SwiftUI",
      "jsx": "JSX",
      "flutter": "Flutter",
  }[dialect_clean]

  if os.path.exists(abs_target):
    if os.listdir(abs_target) and not force:
      print(
          f"❌ [Scaffolder Error] Directory '{target_dir}' already exists and is"
          " not empty. Use --force to overwrite."
      )
      return False
  else:
    os.makedirs(abs_target, exist_ok=True)

  print(
      f"\n  🚀 Initializing new AetherUX project in {target_dir}"
      f" ({dialect_label} dialect)...\n"
  )

  # 1. Recursively copy template files
  for root, dirs, files in os.walk(template_dir):
    rel_path = os.path.relpath(root, template_dir)
    dest_dir = (
        abs_target if rel_path == "." else os.path.join(abs_target, rel_path)
    )
    os.makedirs(dest_dir, exist_ok=True)

    for file in files:
      src_file = os.path.join(root, file)
      dest_file = os.path.join(dest_dir, file)
      _copy_writable(src_file, dest_file)

  # 2. Install canonical type definitions & tsconfig from client/web/runtime.
  #
  # These are deliberately NOT stored in apps/templates/: a checked-in copy can
  # only drift from the canonical files (see tools/testing/template_hygiene_test.py).
  # tsconfig.json's "include" lists both declaration files, so both must be
  # installed or the app silently loses its ambient globals.
  tools_dir = os.path.dirname(os.path.abspath(__file__))
  canonical_runtime_dir = os.path.join(
      project_root, "client", "web", "runtime"
  )
  if not os.path.isdir(canonical_runtime_dir):
    distro_runtime_dir = os.path.abspath(os.path.join(tools_dir, "..", "runtime"))
    if os.path.isdir(distro_runtime_dir):
      canonical_runtime_dir = distro_runtime_dir
  for canonical_name in ("aether.d.ts", "ambient.d.ts", "tsconfig.json"):
    canonical_path = os.path.join(canonical_runtime_dir, canonical_name)
    if not os.path.exists(canonical_path):
      raise FileNotFoundError(
          f"❌ [Scaffolder Error] Canonical file '{canonical_name}' not found at"
          f" {canonical_path}. The scaffolded app would be missing its type"
          " definitions; refusing to generate a broken project."
      )
    _copy_writable(canonical_path, os.path.join(abs_target, canonical_name))

  # 3. Copy canonical design tokens and token mappings
  dest_styles_dir = os.path.join(abs_target, "src", "styles")
  os.makedirs(dest_styles_dir, exist_ok=True)
  canonical_styles_dir = os.path.join(project_root, "core", "styles")
  if not os.path.isdir(canonical_styles_dir):
    distro_styles_dir = os.path.abspath(
        os.path.join(tools_dir, "..", "assets", "styles")
    )
    if os.path.isdir(distro_styles_dir):
      canonical_styles_dir = distro_styles_dir
  canonical_tokens = os.path.join(canonical_styles_dir, "tokens.json")
  if os.path.exists(canonical_tokens):
    _copy_writable(
        canonical_tokens, os.path.join(dest_styles_dir, "tokens.json")
    )

  canonical_tokens_map = os.path.join(canonical_styles_dir, "tokens.map.json")
  if os.path.exists(canonical_tokens_map):
    _copy_writable(
        canonical_tokens_map, os.path.join(dest_styles_dir, "tokens.map.json")
    )

  # 4. Perform {{APP_NAME}} substitutions
  text_files_to_replace = [
      os.path.join(abs_target, "aether_app_config.json"),
      os.path.join(abs_target, "README.md"),
      os.path.join(abs_target, "AGENTS.md"),
      os.path.join(abs_target, "src", "index.kt"),
      os.path.join(abs_target, "src", "index.swift"),
      os.path.join(abs_target, "src", "index.tsx"),
      os.path.join(abs_target, "src", "login.tsx"),
      os.path.join(abs_target, "src", "index.dart"),
      os.path.join(abs_target, "BUILD"),
  ]

  for file_path in text_files_to_replace:
    if os.path.exists(file_path):
      try:
        with open(file_path, "r", encoding="utf-8") as f:
          content = f.read()
        content = content.replace(
            "{{APP_NAME}}", _escape_app_name(app_name, file_path)
        )
        with open(file_path, "w", encoding="utf-8") as f:
          f.write(content)
      except Exception as e:
        print(f"⚠️ Warning: Failed to replace template variables in {file_path}: {e}")

  # 4b. Stage dialect-matched AI agent skills into <abs_target>/.agents/skills/
  skills_root = os.path.join(project_root, "skills")
  if not os.path.isdir(skills_root):
    distro_skills_root = os.path.abspath(os.path.join(tools_dir, "..", "skills"))
    if os.path.isdir(distro_skills_root):
      skills_root = distro_skills_root
  if os.path.isdir(skills_root):
    if dialect_clean == "compose":
      selected_skills = [
          "aether_compose_genui",
          "aether_compose_design_to_code",
          "aether_compose_migrate",
          "aether_a2ui",
          "aether_app_architecture",
      ]
    elif dialect_clean == "swiftui":
      selected_skills = [
          "aether_swiftui_genui",
          "aether_swiftui_design_to_code",
          "aether_swiftui_migrate",
          "aether_a2ui",
          "aether_app_architecture",
      ]
    elif dialect_clean == "flutter":
      selected_skills = [
          "aether_flutter_genui",
          "aether_flutter_design_to_code",
          "aether_flutter_migrate",
          "aether_a2ui",
          "aether_app_architecture",
      ]
    else:
      selected_skills = [
          "aether_jsx_genui",
          "aether_jsx_design_to_code",
          "aether_compose_migrate",
          "aether_swiftui_migrate",
          "aether_flutter_migrate",
          "aether_a2ui",
          "aether_app_architecture",
      ]
    for skill_name in selected_skills:
      src_skill_dir = os.path.join(skills_root, skill_name)
      if os.path.isdir(src_skill_dir):
        dst_skill_dir = os.path.join(
            abs_target, ".agents", "skills", skill_name
        )
        shutil.copytree(src_skill_dir, dst_skill_dir, dirs_exist_ok=True)

  # 5. Dialect-specific filtering and config tailoring
  app_cfg_path = os.path.join(abs_target, "aether_app_config.json")
  app_cfg = {}
  if os.path.exists(app_cfg_path):
    try:
      with open(app_cfg_path, "r", encoding="utf-8") as f:
        app_cfg = json.load(f)
    except Exception:
      app_cfg = {}

  if "kotlin_compiler" not in app_cfg or not isinstance(app_cfg["kotlin_compiler"], dict):
    app_cfg["kotlin_compiler"] = {}
  if "sandbox" not in app_cfg or not isinstance(app_cfg["sandbox"], dict):
    app_cfg["sandbox"] = {}

  all_starter_sets = {
      "compose": (
          "index.kt",
          os.path.join("src", "index.kt"),
          os.path.join("src", "components", "GreetingCard.kt"),
      ),
      "swiftui": (
          "index.swift",
          os.path.join("src", "index.swift"),
          os.path.join("src", "components", "GreetingCard.swift"),
      ),
      "jsx": (
          "index.tsx",
          os.path.join("src", "index.tsx"),
          os.path.join("src", "components", "GreetingCard.tsx"),
      ),
      "flutter": (
          "index.dart",
          os.path.join("src", "index.dart"),
          os.path.join("src", "components", "greeting_card.dart"),
      ),
  }
  entry_route, entry_src, comp_src = all_starter_sets[dialect_clean]
  app_cfg["kotlin_compiler"]["enabled"] = dialect_clean == "compose"
  app_cfg["sandbox"]["trusted_routes"] = [entry_route]
  for other_key, (_, other_entry, other_comp) in all_starter_sets.items():
    if other_key == dialect_clean:
      continue
    for f_rel in (other_entry, other_comp):
      p = os.path.join(abs_target, f_rel)
      if os.path.exists(p):
        try:
          os.remove(p)
        except Exception:
          pass

  norm_platform = (platform or "").strip().lower()
  is_flutter_only = norm_platform == "flutter"
  if is_flutter_only:
    app_cfg["platforms"] = ["flutter", "web"]

  try:
    with open(app_cfg_path, "w", encoding="utf-8") as f:
      json.dump(app_cfg, f, indent=2)
      f.write("\n")
  except Exception as e:
    print(f"⚠️ Warning: Failed to write tailored aether_app_config.json: {e}")

  # 6. Automatically run prebuild to stage client harnesses
  prebuild_app(abs_target, clean=True)

  if target_dir.startswith("/"):
    rel_target_display = target_dir
  else:
    rel_target_display = os.path.relpath(abs_target, os.getcwd())

  print(f"  ✓ Copied template skeleton from apps/templates/{template}")
  print(f'  ✓ Configured aether_app_config.json for "{app_name}"')
  print(
      "  ✓ Installed canonical type definitions (aether.d.ts, ambient.d.ts,"
      " tsconfig.json)"
  )
  print(f"  ✓ Configured {dialect_label} authoring compiler (pure-Rust)")
  print(f"  ✓ Generated entrypoint layout ({entry_src} & src/index.mock.json)")
  print(f"  ✓ Created modular component ({comp_src})")
  print("  ✓ Created design tokens & styles (src/styles/)")
  print("  ✓ Created client version manifests (client_versions.json)")
  if is_flutter_only:
    print("  ✓ Staged Flutter client package (flutter/)")
  else:
    print("  ✓ Staged Android mobile harness (android/)")
    print("  ✓ Staged iOS mobile harness (ios/)")

  print(f"\n  🎉 Success! Created {app_name} at {rel_target_display}\n")
  print("  Next steps:")
  print(f"    cd {rel_target_display}")
  print("    bin/aether dev      # Start the live development server & Studio")
  print("    bin/aether build    # Compile multiplatform bundles\n")

  return True


def resolve_native_view_packages(
    abs_app_dir: str, config: dict, out_dir: str | None = None
) -> list | None:
  """Resolves the app's native view packages and reconciles client versions.

  Writes aether.lock.json and aether_native_views.d.ts (into abs_app_dir for
  scaffolded apps that carry aether.d.ts, or out_dir for in-tree apps), writes
  any missing client_versions.json entries, and returns the packages. Prints the
  user-facing error and returns None when a package can't be resolved or the
  linked packages don't match an existing client version
  (native_views/README.md §5): the build must fail.
  """
  try:
    packages = native_view_packages.resolve_app_packages(abs_app_dir, config)
    native_view_packages.run_package_builds(packages, config)
    meta_dir = (
        abs_app_dir
        if os.path.exists(os.path.join(abs_app_dir, "aether.d.ts"))
        else (out_dir or abs_app_dir)
    )
    os.makedirs(meta_dir, exist_ok=True)
    native_view_packages.write_lockfile(meta_dir, packages)
    native_view_packages.write_declarations(meta_dir, packages)
    native_view_packages.write_kotlin_declarations(meta_dir, packages)
    native_view_packages.reconcile_client_versions(
        abs_app_dir, config, packages
    )
    packages = native_view_packages.run_asset_compilers(
        packages, config, abs_app_dir, meta_dir
    )
  except native_view_packages.PackageError as e:
    print(f"❌ [Native Views] {e}")
    return None
  return packages


def _package_dir_name(pkg) -> str:
  """A filesystem-safe directory name for a package (`@aether/lottie` -> `aether_lottie`)."""
  return re.sub(r"[^A-Za-z0-9_]+", "_", pkg.name.lstrip("@")).strip("_")


def _stage_script_modules(
    packages: list, platform: str, dest_dir: str, abs_app_dir: str
) -> None:
  """Stages the packages' `script_modules` and their index for `platform`."""
  roots = [build_common.find_workspace_root(abs_app_dir), abs_app_dir]
  try:
    index = native_view_packages.stage_script_modules(
        packages, platform, dest_dir, roots
    )
  except native_view_packages.PackageError as e:
    print(f"❌ [Native Views] {e}")
    sys.exit(1)
  if index:
    print(f"  ✓ Staged package script modules ({platform})")


def _stage_app_assets(packages: list, platform: str, dest_dir: str) -> None:
  """Stages what the packages' `asset_compilers` wrote for `platform`."""
  try:
    count = native_view_packages.stage_app_assets(packages, platform, dest_dir)
  except native_view_packages.PackageError as e:
    print(f"❌ [Native Views] {e}")
    sys.exit(1)
  if count:
    print(f"  ✓ Staged {count} compiled app assets ({platform})")


def _write_stamp(path: str, packages: list, platform: str, config: dict):
  stamp = native_view_packages.stamp_data(
      packages,
      platform,
      native_view_packages.client_version_for(config, platform),
  )
  os.makedirs(os.path.dirname(path), exist_ok=True)
  with open(path, "w", encoding="utf-8") as f:
    json.dump(stamp, f, indent=2, sort_keys=True)
    f.write("\n")


def stage_native_views_and_registry(
    abs_app_dir: str, dest_android: str, packages: list, config: dict
):
  """Stages each package's Android sources and emits NativeViewsRegistry.kt."""
  android_native_pkg_dir = os.path.join(
      dest_android,
      "app",
      "src",
      "main",
      "java",
      "com",
      "google",
      "aetherux",
      "app",
      "native",
  )
  if os.path.exists(android_native_pkg_dir):
    shutil.rmtree(android_native_pkg_dir)
  os.makedirs(android_native_pkg_dir, exist_ok=True)

  dest_jni_root = os.path.join(dest_android, "app", "src", "main", "jniLibs")
  for pkg in packages:
    if not pkg.implements("android"):
      print(
          f"  ⏭️  {pkg.name}: no Android implementation (renders its fallback)"
      )
      continue
    pkg_dir = os.path.join(android_native_pkg_dir, _package_dir_name(pkg))
    os.makedirs(pkg_dir, exist_ok=True)
    for src in pkg.sources("android"):
      shutil.copyfile(src, os.path.join(pkg_dir, os.path.basename(src)))
    jni_rel = pkg.manifest["android"].get("jni_libs")
    if jni_rel:
      env_path = native_view_packages.expand_env_path(jni_rel)
      jni_src = (
          env_path if env_path is not None else os.path.join(pkg.root, jni_rel)
      )
      if not jni_src or not os.path.isdir(jni_src):
        fallback_jni = os.path.join(
            pkg.root, "vendor/mobile/android/src/main/jniLibs"
        )
        if os.path.isdir(fallback_jni):
          jni_src = fallback_jni
      if not jni_src or not os.path.isdir(jni_src):
        print(
            f"  ⚠️  {pkg.name}: JNI libraries not found ({jni_rel}); skipping"
        )
        jni_src = ""
      for root, _, files in os.walk(jni_src) if jni_src else ():
        for fname in files:
          if fname.endswith(".so"):
            abi_dir = os.path.join(
                dest_jni_root, os.path.relpath(root, jni_src)
            )
            os.makedirs(abi_dir, exist_ok=True)
            shutil.copy2(
                os.path.join(root, fname), os.path.join(abi_dir, fname)
            )
    print(f"  ✓ Bundled native view {pkg.name}@{pkg.version} ({pkg.component})")

  with open(
      os.path.join(android_native_pkg_dir, "NativeViewsRegistry.kt"),
      "w",
      encoding="utf-8",
  ) as f:
    f.write(native_view_packages.kotlin_registry(packages))
  _write_stamp(
      os.path.join(
          dest_android,
          "app",
          "src",
          "main",
          "assets",
          "aether_native_views.json",
      ),
      packages,
      "android",
      config,
  )
  _stage_script_modules(
      packages,
      "android",
      os.path.join(dest_android, "app", "src", "main", "assets"),
      abs_app_dir,
  )
  _stage_app_assets(
      packages,
      "android",
      os.path.join(dest_android, "app", "src", "main", "assets"),
  )
  # The packages' Maven dependencies, applied by the harness's build.gradle.kts, so an app
  # without a package carries none of its libraries.
  with open(
      os.path.join(dest_android, "app", "native_views.gradle.kts"),
      "w",
      encoding="utf-8",
  ) as f:
    f.write(native_view_packages.gradle_dependencies(packages))
  # Extra Maven repositories those dependencies need (JitPack, say), read by
  # the harness's settings.gradle.kts.
  with open(
      os.path.join(dest_android, "app", "native_views.repositories"),
      "w",
      encoding="utf-8",
  ) as f:
    f.write(native_view_packages.gradle_repositories(packages))
  # Maven modules built from a local engine checkout instead
  # (`android.maven_local`), also read by settings.gradle.kts.
  with open(
      os.path.join(dest_android, "app", "native_views.substitutions"),
      "w",
      encoding="utf-8",
  ) as f:
    f.write(native_view_packages.gradle_substitutions(packages))


# Where each platform's `src/host_functions/` file and companion directory land in its staged
# harness, and the default written when the app provides none: the harness calls
# `AppHostFunctions.registerAll` either way.
_HOST_FUNCTIONS = {
    "android": (
        "android.kt",
        "android",
        ".kt",
        os.path.join(
            "app",
            "src",
            "main",
            "java",
            "com",
            "google",
            "aetherux",
            "app",
            "host",
            "AppHostFunctions.kt",
        ),
        native_view_packages.kotlin_default_host_functions,
    ),
    "ios": (
        "ios.swift",
        "ios",
        ".swift",
        os.path.join("Sources", "Host", "AppHostFunctions.swift"),
        native_view_packages.swift_default_host_functions,
    ),
    "macos": (
        "macos.swift",
        "macos",
        ".swift",
        os.path.join("Sources", "Host", "AppHostFunctions.swift"),
        native_view_packages.swift_default_host_functions,
    ),
}


# Swift basenames owned by the iOS/macOS harness and staged generator targets under `Sources/`.
# Xcode Debug builds reject duplicate `.swift` basenames in the same target even across subdirs.
_RESERVED_APPLE_SWIFT_BASENAMES = frozenset({
    "aetherapp.swift",
    "contentview.swift",
    "nativeviewsregistry.swift",
    "aethergeneratedappintents.swift",
    "mediacast.swift",
})


def _ensure_within_host_root(path: str, real_root: str, root_label: str) -> str:
  """Ensures `path` resolves inside `real_root` and returns its real path."""
  real_path = os.path.realpath(path)
  try:
    inside = os.path.commonpath([real_root, real_path]) == real_root
  except ValueError:
    inside = False
  if not inside:
    raise ValueError(
        f"Host functions path {path!r} escapes {root_label} via symlink or"
        " path traversal"
    )
  return real_path


def _collect_host_function_sources(
    host_src_root: str,
    real_host_root: str,
    src_name: str,
    src_dir_name: str,
    ext: str,
    dest_entry_name: str,
    unique_basenames: bool = False,
) -> tuple[str | None, list[tuple[str, str]]]:
  """Collects and validates single-file and companion-directory host sources."""
  single = os.path.join(host_src_root, src_name)
  single_path: str | None = None
  if os.path.islink(single) or os.path.exists(single):
    _ensure_within_host_root(single, real_host_root, "src/host_functions/")
    if os.path.islink(single) and not os.path.isfile(single):
      raise ValueError(
          f"Host functions entry {single!r} is a broken or non-file symlink"
      )
    if os.path.isfile(single):
      single_path = single

  companion_dir = os.path.join(host_src_root, src_dir_name)
  dir_files: list[tuple[str, str]] = []
  seen_lower: dict[str, tuple[str, str]] = {}
  seen_basenames: dict[str, str] = {}
  if single_path is not None:
    single_label = f"src/host_functions/{src_name}"
    seen_lower[dest_entry_name.lower()] = (single_label, dest_entry_name)
    if unique_basenames:
      seen_basenames[dest_entry_name.lower()] = single_label

  if os.path.islink(companion_dir) or os.path.exists(companion_dir):
    real_companion = _ensure_within_host_root(
        companion_dir, real_host_root, "src/host_functions/"
    )
    if os.path.islink(companion_dir) and not os.path.isdir(companion_dir):
      raise ValueError(
          f"Host functions directory {companion_dir!r} is a broken or"
          " non-directory symlink"
      )
    if os.path.isdir(companion_dir):
      visited_dirs = {real_companion}
      for root, dirs, files in os.walk(companion_dir, followlinks=True):
        next_dirs: list[str] = []
        for d in sorted(dirs):
          d_path = os.path.join(root, d)
          real_d = _ensure_within_host_root(
              d_path, real_host_root, "src/host_functions/"
          )
          if real_d in visited_dirs:
            raise ValueError(
                f"Host functions directory {d_path!r} is a duplicate or cyclic"
                " symlink"
            )
          visited_dirs.add(real_d)
          next_dirs.append(d)
        dirs[:] = next_dirs
        for fname in sorted(files):
          if not fname.endswith(ext):
            continue
          f_path = os.path.join(root, fname)
          _ensure_within_host_root(
              f_path, real_host_root, "src/host_functions/"
          )
          if not os.path.isfile(f_path):
            raise ValueError(
                f"Host functions file {f_path!r} is a broken or non-file"
                " symlink"
                if os.path.islink(f_path)
                else f"Host functions file {f_path!r} is not a regular file"
            )
          rel = os.path.relpath(f_path, companion_dir)
          rel_posix = rel.replace(os.sep, "/")
          key = rel_posix.lower()
          src_label = f"src/host_functions/{src_dir_name}/{rel_posix}"
          if key in seen_lower:
            prev_label, prev_dest = seen_lower[key]
            raise ValueError(
                f"Host functions filename collision between {prev_label!r}"
                f" (maps to {prev_dest!r}) and {src_label!r}"
                f" (maps to {rel_posix!r})"
            )
          if unique_basenames:
            base_lower = fname.lower()
            if base_lower in _RESERVED_APPLE_SWIFT_BASENAMES:
              raise ValueError(
                  f"Host functions file {src_label!r} collides with reserved"
                  f" Apple harness filename {fname!r}; rename the file"
              )
            if base_lower in seen_basenames:
              raise ValueError(
                  "Host functions Swift filename collision between"
                  f" {seen_basenames[base_lower]!r} and {src_label!r}"
                  f" (duplicate basename {fname!r}; Xcode requires unique"
                  " .swift filenames across subdirectories)"
              )
            seen_basenames[base_lower] = src_label
          seen_lower[key] = (src_label, rel_posix)
          dir_files.append((f_path, rel))

  return single_path, dir_files


def stage_host_functions(abs_app_dir: str, dest: str, platform: str):
  """Stages `src/host_functions/<platform file>` and/or `<platform>/`, or the empty default."""
  src_name, src_dir_name, ext, rel_dest, default_source = _HOST_FUNCTIONS[
      platform
  ]
  dest_entry_name = os.path.basename(rel_dest)
  host_dir = os.path.join(dest, os.path.dirname(rel_dest))

  src_root = os.path.join(abs_app_dir, "src")
  real_src_root = os.path.realpath(src_root)
  host_src_root = os.path.join(src_root, "host_functions")
  if os.path.islink(host_src_root) or os.path.exists(host_src_root):
    real_host_root = _ensure_within_host_root(
        host_src_root, real_src_root, "src/"
    )
  else:
    real_host_root = os.path.realpath(host_src_root)

  unique_basenames = platform in ("ios", "macos")
  single_path, dir_files = _collect_host_function_sources(
      host_src_root,
      real_host_root,
      src_name,
      src_dir_name,
      ext,
      dest_entry_name,
      unique_basenames=unique_basenames,
  )
  used_src_name = src_name
  used_dir_name = src_dir_name
  if platform == "macos" and single_path is None and not dir_files:
    single_path, dir_files = _collect_host_function_sources(
        host_src_root,
        real_host_root,
        "ios.swift",
        "ios",
        ".swift",
        dest_entry_name,
        unique_basenames=True,
    )
    used_src_name = "ios.swift"
    used_dir_name = "ios"

  # The whole directory is generated: a function file the app since deleted must not linger.
  if os.path.islink(host_dir):
    os.unlink(host_dir)
  elif os.path.exists(host_dir):
    _make_tree_writable(host_dir)
    shutil.rmtree(host_dir)
  os.makedirs(host_dir, exist_ok=True)

  if single_path is None and not dir_files:
    with open(os.path.join(dest, rel_dest), "w", encoding="utf-8") as f:
      f.write(default_source())
    return

  if single_path is not None:
    shutil.copyfile(single_path, os.path.join(dest, rel_dest))
    print(f"  ✓ Bundled host functions (src/host_functions/{used_src_name})")
  if dir_files:
    for f_path, rel in dir_files:
      dst_file = os.path.join(host_dir, rel)
      os.makedirs(os.path.dirname(dst_file), exist_ok=True)
      shutil.copyfile(f_path, dst_file)
    print(
        f"  ✓ Bundled {len(dir_files)} host function file(s) from"
        f" src/host_functions/{used_dir_name}/"
    )


def route_mode() -> str:
  """How the mobile harness resolves routes: "dev" (dev server first) or "production".

  Defaults to "dev" so development builds fetch from the dev server first
  (`remote() ?: local()`) and fall back to bundled routes + mock state deltas
  offline. Switches to "production" (`local() ?: remote()`) when
  `--mode=production`, `AETHER_MODE=production`, `AETHER_PROD=1`, or
  `AETHER_RELEASE=1` is set.
  """
  raw_mode = os.environ.get("AETHER_MODE", "").strip().lower()
  if raw_mode in ("production", "prod", "release"):
    return "production"
  if raw_mode in ("dev", "development"):
    return "dev"
  if os.environ.get("AETHER_PROD", "").strip().lower() in ("1", "true", "yes"):
    return "production"
  if os.environ.get("AETHER_RELEASE", "").strip().lower() in (
      "1",
      "true",
      "yes",
  ):
    return "production"
  return "dev"


def stage_network_config(abs_app_dir: str, project_root: str, dest_android: str, config: dict):
  """Extracts host/port from config and writes aether_network_config.json to assets."""
  srv_node = config.get("server", {})
  raw_host = srv_node.get("host", "127.0.0.1")
  port = srv_node.get("port", 8080)
  if raw_host in ["127.0.0.1", "localhost", "0.0.0.0"]:
    host = "10.0.2.2"
  else:
    host = raw_host

  default_route = config.get("default_route", "/index")

  assets_dir = os.path.join(dest_android, "app", "src", "main", "assets")
  os.makedirs(assets_dir, exist_ok=True)

  net_config = {
      "host": host,
      "port": port,
      "subscribe_path": "/_aether/api/v1/subscribe",
      "default_route": default_route,
      "client_version": native_view_packages.client_version_for(
          config, "android"
      ),
      "mode": route_mode(),
  }

  net_config_path = os.path.join(assets_dir, "aether_network_config.json")
  with open(net_config_path, "w", encoding="utf-8") as f:
    json.dump(net_config, f, indent=2)


def stage_app_strings(dest_android: str, config: dict, app_name: str):
  """Generates res/values/strings.xml, syncs versionName, and names the Gradle root project."""
  app_title = config.get("name", app_name)
  product_name = app_product_name(config, app_name, platform="android")
  app_version = str(config.get("version") or "1.0").strip() or "1.0"
  android_cfg = (
      config.get("android") if isinstance(config.get("android"), dict) else {}
  )
  application_id = str(
      android_cfg.get("application_id")
      or android_cfg.get("package_name")
      or config.get("application_id")
      or ""
  ).strip()
  raw_version_code = (
      android_cfg.get("version_code")
      or config.get("version_code")
      or config.get("build_number")
  )
  version_code = str(raw_version_code).strip() if raw_version_code else ""
  values_dir = os.path.join(dest_android, "app", "src", "main", "res", "values")
  os.makedirs(values_dir, exist_ok=True)

  strings_xml = f"""<resources>
    <string name="app_name">{app_title}</string>
</resources>
"""
  with open(os.path.join(values_dir, "strings.xml"), "w", encoding="utf-8") as f:
    f.write(strings_xml)

  settings_path = os.path.join(dest_android, "settings.gradle.kts")
  if os.path.isfile(settings_path):
    try:
      with open(settings_path, "r", encoding="utf-8") as f:
        settings_text = f.read()
      updated_settings = re.sub(
          r'rootProject\.name\s*=\s*"[^"]*"',
          f'rootProject.name = "{product_name}"',
          settings_text,
          count=1,
      )
      if updated_settings != settings_text:
        with open(settings_path, "w", encoding="utf-8") as f:
          f.write(updated_settings)
    except OSError:
      pass

  gradle_path = os.path.join(dest_android, "app", "build.gradle.kts")
  if os.path.isfile(gradle_path):
    try:
      with open(gradle_path, "r", encoding="utf-8") as f:
        gradle_text = f.read()
      gradle_text = re.sub(
          r'versionName\s*=\s*"[^"]*"',
          f'versionName = "{app_version}"',
          gradle_text,
      )
      if application_id:
        gradle_text = re.sub(
            r'applicationId\s*=\s*"[^"]*"',
            f'applicationId = "{application_id}"',
            gradle_text,
        )
      if version_code.isdigit():
        gradle_text = re.sub(
            r"versionCode\s*=\s*\d+",
            f"versionCode = {version_code}",
            gradle_text,
        )
      with open(gradle_path, "w", encoding="utf-8") as f:
        f.write(gradle_text)
    except OSError:
      pass


def resolve_mobile_dist_dir(abs_app_dir: str, out_app_dir: str = "") -> str:
  """The app's built `dist` to stage into the mobile harnesses.

  `AETHER_DIST_DIR` wins. Otherwise the first of the build output's `dist`
  (`bazel-bin/<app>/dist`) and the in-tree `<app>/dist` that holds the route
  bundles: a build can leave a partial in-tree `dist` (scripts and styles only)
  while the bundles land in the build output, and staging that one ships an app
  with no installed routes.
  """
  explicit = os.environ.get("AETHER_DIST_DIR")
  if explicit:
    return explicit
  candidates = [os.path.join(abs_app_dir, "dist")]
  if out_app_dir:
    candidates.insert(0, os.path.join(out_app_dir, "dist"))
  for cand in candidates:
    if os.path.isdir(os.path.join(cand, "_aether", "bundles")):
      return cand
  return candidates[-1]


def stage_mobile_assets(abs_app_dir: str, dest_android: str, dist_dir: str = ""):
  """Copies pre-compiled protobuf bundles, tokens, styles, and routes into assets/."""
  dist_dir = dist_dir or resolve_mobile_dist_dir(abs_app_dir)
  assets_dir = os.path.join(dest_android, "app", "src", "main", "assets")
  os.makedirs(assets_dir, exist_ok=True)

  if os.path.exists(dist_dir):
    # Copy _aether bundles, styles, manifests if present (skipping .gz and non-Android bundles)
    dist_aether = os.path.join(dist_dir, "_aether")
    if os.path.exists(dist_aether):
      dest_aether = os.path.join(assets_dir, "_aether")
      if os.path.exists(dest_aether):
        try:
          shutil.rmtree(dest_aether)
        except Exception:
          pass
      for root, _, files in os.walk(dist_aether):
        rel_path = os.path.relpath(root, dist_aether)
        target_dir = os.path.join(dest_aether, rel_path) if rel_path != "." else dest_aether
        os.makedirs(target_dir, exist_ok=True)
        for f in files:
          if f.endswith(_PRECOMPRESSED_SUFFIXES) or any(
              tag in f for tag in (".ios.", ".web.", ".global.", ".flutter.")
          ):
            continue
          src_file = os.path.join(root, f)
          dest_file = os.path.join(target_dir, f)
          try:
            _copy_writable(src_file, dest_file)
          except Exception:
            pass

    # Copy static images and route .pb layouts from dist/ into assets/
    _purge_precompressed_files(os.path.join(assets_dir, "images"))
    for root, dirs, files in os.walk(dist_dir):
      dirs[:] = [d for d in dirs if d != "_aether"]
      rel_path = os.path.relpath(root, dist_dir)
      for f in files:
        if f.endswith(_PRECOMPRESSED_SUFFIXES):
          continue
        is_route_pb = f.endswith(".pb")
        is_image_asset = rel_path == "images" or rel_path.startswith("images" + os.sep)
        if not (is_route_pb or is_image_asset):
          continue
        target_dir = os.path.join(assets_dir, rel_path) if rel_path != "." else assets_dir
        os.makedirs(target_dir, exist_ok=True)
        try:
          _copy_writable(os.path.join(root, f), os.path.join(target_dir, f))
        except Exception:
          pass

    # Ensure assets/main.pb points to the root entrypoint LayoutResponse (index.pb or main.pb)
    for root_pb in ["main.pb", "index.pb", "latest_eager.pb", "latest.pb"]:
      cand_pb = os.path.join(dist_dir, root_pb)
      if os.path.exists(cand_pb):
        try:
          _copy_writable(cand_pb, os.path.join(assets_dir, "main.pb"))
          break
        except Exception:
          pass

    # Install-time native asset seed (typed StyleSheet + Android DesignTokens).
    # LayoutCache.loadBundledNativeSeed() reads it from assets/aether/seed.pb.
    android_seed = os.path.join(
        dist_dir, "_aether", "bundles", "aether_seed.android.pb"
    )
    if os.path.exists(android_seed):
      seed_dir = os.path.join(assets_dir, "aether")
      os.makedirs(seed_dir, exist_ok=True)
      _copy_writable(android_seed, os.path.join(seed_dir, "seed.pb"))

    icons_pb = os.path.join(dist_dir, "_aether", "bundles", "aether_icons.pb")
    if os.path.exists(icons_pb):
      _copy_writable(icons_pb, os.path.join(assets_dir, "aether_icons.pb"))

    dest_res = os.path.join(dest_android, "app", "src", "main", "res")
    _purge_precompressed_files(dest_res)
    dist_android_res = os.path.join(dist_dir, "android", "res")
    if os.path.isdir(dist_android_res):
      for root, _, files in os.walk(dist_android_res):
        rel_res = os.path.relpath(root, dist_android_res)
        target_res_dir = (
            os.path.join(dest_res, rel_res) if rel_res != "." else dest_res
        )
        os.makedirs(target_res_dir, exist_ok=True)
        for fname in files:
          if fname.endswith(_PRECOMPRESSED_SUFFIXES):
            continue
          _copy_writable(
              os.path.join(root, fname), os.path.join(target_res_dir, fname)
          )
    dist_playstore = os.path.join(dist_dir, "android", "playstore-icon.png")
    if os.path.isfile(dist_playstore):
      _copy_writable(
          dist_playstore,
          os.path.join(
              dest_android, "app", "src", "main", "playstore-icon.png"
          ),
      )

  # Scripting uses the Boa engine, which is compiled into the core Rust
  # crate behind the `boa_scripting` cargo feature. There is no separate
  # engine asset to stage: `stage_android_core_library` picks the core library
  # with or without it.


def stage_android_core_library(
    dest_android: str, out_root: str, scripting_enabled: bool
) -> bool:
  """Stages the Aether core JNI library the app's `scripting` setting selects.

  An app with scripting disabled gets the lean library, which does not contain
  the Boa engine. The other variant is removed, so changing the setting never
  ships both. `bin/aether build --platform=android` builds the selected library
  into `out_root` before prebuilding. Returns whether the library was staged.
  """
  wanted = ANDROID_CORE_LIBS[scripting_enabled]
  abi_dir = os.path.join(
      dest_android, "app", "src", "main", "jniLibs", ANDROID_CORE_ABI
  )
  os.makedirs(abi_dir, exist_ok=True)
  for name in ANDROID_CORE_LIBS.values():
    staged = os.path.join(abi_dir, name)
    if os.path.exists(staged):
      os.remove(staged)
  src = os.path.join(out_root, "client", "core", "android", wanted)
  if not os.path.exists(src):
    print(
        f"  ⚠️  Aether core library not built: {src} (run bin/aether build"
        " --platform=android)"
    )
    return False
  dst = os.path.join(abi_dir, wanted)
  _copy_writable(src, dst)
  mode = "scripting enabled" if scripting_enabled else "scripting disabled, no Boa"
  print(f"  ✓ Staged Aether core library {wanted} ({mode})")
  return True


def stage_ios_core_library(
    dest_ios: str, out_root: str, scripting_enabled: bool
) -> bool:
  """Stages the Aether core iOS library the app's `scripting` setting selects.

  An app with scripting disabled gets the lean library, which does not contain
  the Boa engine. The other variant is removed, so changing the setting never
  ships both. `bin/aether build --platform=ios` builds the selected library
  into `out_root` before prebuilding. Returns whether the library was staged.
  """
  wanted = IOS_CORE_LIBS[scripting_enabled]
  frameworks_dir = os.path.join(dest_ios, "Frameworks")
  os.makedirs(frameworks_dir, exist_ok=True)
  for name in IOS_CORE_LIBS.values():
    staged = os.path.join(frameworks_dir, name)
    if os.path.exists(staged):
      os.remove(staged)
  ios_core_dir = os.path.join(out_root, "client", "core", "ios")
  src = os.path.join(ios_core_dir, wanted)
  if not os.path.exists(src):
    stem = os.path.splitext(wanted)[0]
    rlib_matches = sorted(
        glob.glob(os.path.join(ios_core_dir, f"{stem}-*.rlib"))
    )
    if rlib_matches:
      src = rlib_matches[0]
  if not os.path.exists(src):
    print(
        f"  ⚠️  Aether iOS core library not built: {src} (run bin/aether build"
        " --platform=ios)"
    )
    return False
  dst = os.path.join(frameworks_dir, wanted)
  _copy_writable(src, dst)
  sim_frameworks_dir = os.path.join(dest_ios, "Frameworks-iphonesimulator")
  if os.path.isdir(sim_frameworks_dir):
    for name in IOS_CORE_LIBS.values():
      staged_sim = os.path.join(sim_frameworks_dir, name)
      if os.path.exists(staged_sim):
        os.remove(staged_sim)
  sim_src = os.path.join(out_root, "client", "core", "ios_sim", wanted)
  if os.path.isfile(sim_src):
    os.makedirs(sim_frameworks_dir, exist_ok=True)
    _copy_writable(sim_src, os.path.join(sim_frameworks_dir, wanted))
  mode = (
      "scripting enabled" if scripting_enabled else "scripting disabled, no Boa"
  )
  print(f"  ✓ Staged Aether iOS core library {wanted} ({mode})")
  return True


def stage_macos_core_library(
    dest_macos: str, out_root: str, scripting_enabled: bool
) -> bool:
  """Stages the Aether core macOS library the app's `scripting` setting selects."""
  wanted = MACOS_CORE_LIBS[scripting_enabled]
  frameworks_dir = os.path.join(dest_macos, "Frameworks")
  os.makedirs(frameworks_dir, exist_ok=True)
  for name in MACOS_CORE_LIBS.values():
    staged = os.path.join(frameworks_dir, name)
    if os.path.exists(staged):
      os.remove(staged)
  macos_core_dir = os.path.join(out_root, "client", "core", "macos")
  src = os.path.join(macos_core_dir, wanted)
  if not os.path.exists(src):
    stem = os.path.splitext(wanted)[0]
    rlib_matches = sorted(
        glob.glob(os.path.join(macos_core_dir, f"{stem}-*.rlib"))
    )
    if rlib_matches:
      src = rlib_matches[0]
  if not os.path.exists(src):
    print(
        f"  ⚠️  Aether macOS core library not built: {src} (run bin/aether"
        " build --platform=macos)"
    )
    return False
  dst = os.path.join(frameworks_dir, wanted)
  _copy_writable(src, dst)
  mode = (
      "scripting enabled" if scripting_enabled else "scripting disabled, no Boa"
  )
  print(f"  ✓ Staged Aether macOS core library {wanted} ({mode})")
  return True


_SWIFT_ACCESSORS_CACHE: dict[str, tuple[str, str]] = {}


def _swift_node_accessors(project_root: str) -> tuple[str, str] | None:
  """Returns (UpbNodeBridge.swift, UpbNode.swift) rendered from layout.proto."""
  proto_candidates = [
      os.path.join(project_root, "protocol", "layout.proto"),
      os.path.join(find_project_root(), "protocol", "layout.proto"),
  ]
  proto_path = next((p for p in proto_candidates if os.path.isfile(p)), "")
  if not proto_path:
    return None
  proto_path = os.path.abspath(proto_path)
  if proto_path in _SWIFT_ACCESSORS_CACHE:
    return _SWIFT_ACCESSORS_CACHE[proto_path]
  try:
    try:
      gen_node_accessors = importlib.import_module("gen_node_accessors")
    except ModuleNotFoundError:
      gen_candidates = [
          os.path.join(project_root, "tools", "gen_node_accessors.py"),
          os.path.join(
              os.path.dirname(os.path.abspath(__file__)),
              "gen_node_accessors.py",
          ),
      ]
      gen_path = next((p for p in gen_candidates if os.path.isfile(p)), "")
      if not gen_path:
        return None
      spec = importlib.util.spec_from_file_location(
          "gen_node_accessors", gen_path
      )
      if spec is None or spec.loader is None:
        return None
      gen_node_accessors = importlib.util.module_from_spec(spec)
      spec.loader.exec_module(gen_node_accessors)
    with open(proto_path, "r", encoding="utf-8") as f:
      proto_text = f.read()
    messages, enums, _ = gen_node_accessors.parse_proto(proto_text)
    if "UINode" not in messages:
      return None
    accessors = gen_node_accessors.collect(
        messages, enums, "UINode", [], [], 0, [], {"UINode"}
    )
    by_name = {}
    for acc in accessors:
      by_name.setdefault(acc.jni_name, acc)
    accessors = sorted(by_name.values(), key=lambda a: a.jni_name)
    bridge_text = gen_node_accessors.render_swift_bridge(accessors)
    node_text = gen_node_accessors.render_swift_node(
        accessors, gen_node_accessors.parse_proto_enums(proto_text)
    )
    _SWIFT_ACCESSORS_CACHE[proto_path] = (bridge_text, node_text)
    return bridge_text, node_text
  except (ImportError, OSError, ValueError, AttributeError):
    return None


def stage_apple_sdk_and_bindings(
    project_root: str,
    dest_dir: str,
    out_root: str,
    platform: str,
    scripting_enabled: bool,
) -> bool:
  """Stages AetherUXSdk, generated UPB node accessors, and UniFFI bindings into SDK/."""
  sdk_candidates = [
      os.path.join(project_root, "client", "ios", "swiftui", "sdk"),
      os.path.join(find_project_root(), "client", "ios", "swiftui", "sdk"),
  ]
  sdk_src_dir = next((d for d in sdk_candidates if os.path.isdir(d)), "")
  sdk_dest_dir = os.path.join(dest_dir, "SDK", "AetherUXSdk")
  if os.path.exists(sdk_dest_dir):
    shutil.rmtree(sdk_dest_dir)
  os.makedirs(sdk_dest_dir, exist_ok=True)

  if sdk_src_dir:
    for fname in sorted(os.listdir(sdk_src_dir)):
      if fname.endswith(".swift"):
        _copy_writable(
            os.path.join(sdk_src_dir, fname),
            os.path.join(sdk_dest_dir, fname),
        )

  if not os.path.isfile(
      os.path.join(sdk_dest_dir, "UpbNodeBridge.swift")
  ) or not os.path.isfile(os.path.join(sdk_dest_dir, "UpbNode.swift")):
    generated = _swift_node_accessors(project_root)
    if generated is not None:
      bridge_text, node_text = generated
      with open(
          os.path.join(sdk_dest_dir, "UpbNodeBridge.swift"),
          "w",
          encoding="utf-8",
      ) as f:
        f.write(bridge_text)
      with open(
          os.path.join(sdk_dest_dir, "UpbNode.swift"),
          "w",
          encoding="utf-8",
      ) as f:
        f.write(node_text)

  ffi_dir = os.path.join(dest_dir, "SDK", "aether_client_core_sharedFFI")
  ffi_inc_dir = os.path.join(ffi_dir, "include")
  core_swift_dir = os.path.join(dest_dir, "SDK", "aether_client_core_shared")
  os.makedirs(ffi_inc_dir, exist_ok=True)
  os.makedirs(core_swift_dir, exist_ok=True)

  with open(os.path.join(ffi_dir, "shim.c"), "w", encoding="utf-8") as f:
    f.write("// C target shim for SwiftPM.\ntypedef int aether_ffi_shim_t;\n")

  bindings_subdir = (
      "aether_client_swift_bindings"
      if scripting_enabled
      else "aether_client_swift_bindings_lean"
  )
  genfiles_root = re.sub(r"-bin(?=/|$)", "-genfiles", out_root)
  search_dirs = [
      os.path.join(out_root, "client", "core", platform, bindings_subdir),
      os.path.join(out_root, "client", "core", platform),
      os.path.join(genfiles_root, "client", "core", platform, bindings_subdir),
      os.path.join(genfiles_root, "client", "core", platform),
      os.path.join(project_root, "client", "core", platform, bindings_subdir),
      os.path.join(project_root, "client", "core", platform),
  ]
  found_dir = next(
      (
          d
          for d in search_dirs
          if os.path.isfile(os.path.join(d, "aether_client_core_shared.swift"))
          and os.path.isfile(os.path.join(d, "aether_client_core_sharedFFI.h"))
      ),
      "",
  )
  if found_dir:
    _copy_writable(
        os.path.join(found_dir, "aether_client_core_shared.swift"),
        os.path.join(core_swift_dir, "aether_client_core_shared.swift"),
    )
    _copy_writable(
        os.path.join(found_dir, "aether_client_core_sharedFFI.h"),
        os.path.join(ffi_inc_dir, "aether_client_core_sharedFFI.h"),
    )
    modulemap_src = os.path.join(
        found_dir, "aether_client_core_sharedFFI.modulemap"
    )
    if os.path.isfile(modulemap_src):
      _copy_writable(
          modulemap_src, os.path.join(ffi_inc_dir, "module.modulemap")
      )
      _copy_writable(
          modulemap_src,
          os.path.join(ffi_inc_dir, "aether_client_core_sharedFFI.modulemap"),
      )
    else:
      with open(
          os.path.join(ffi_inc_dir, "module.modulemap"), "w", encoding="utf-8"
      ) as f:
        f.write(
            "module aether_client_core_sharedFFI {\n"
            '    header "aether_client_core_sharedFFI.h"\n'
            "    export *\n"
            "}\n"
        )
    return True

  if not os.path.isfile(os.path.join(ffi_inc_dir, "module.modulemap")):
    with open(
        os.path.join(ffi_inc_dir, "module.modulemap"), "w", encoding="utf-8"
    ) as f:
      f.write(
          "module aether_client_core_sharedFFI {\n"
          '    header "aether_client_core_sharedFFI.h"\n'
          "    export *\n"
          "}\n"
      )
  return False


def _pbx_id(key: str) -> str:
  """Deterministic 24-hex-character Xcode PBX object identifier."""
  return hashlib.sha1(key.encode("utf-8")).hexdigest()[:24].upper()


_RESERVED_APPLE_MODULE_NAMES = frozenset({
    "AetherUXSdk",
    "aether_client_core_shared",
    "aether_client_core_sharedFFI",
    "Swift",
    "SwiftUI",
    "Foundation",
    "UIKit",
    "AppKit",
})


def app_product_name(
    config: dict[str, Any] | None,
    fallback: str = "",
    platform: str = "",
) -> str:
  """Derives a clean PascalCase identifier (e.g. `ThreeLiveStudio`) for native projects."""
  cfg = config if isinstance(config, dict) else {}
  raw = ""
  if platform:
    plat_cfg = cfg.get(platform)
    if isinstance(plat_cfg, dict):
      raw = str(plat_cfg.get("product_name") or "").strip()
  if not raw:
    raw = str(
        cfg.get("product_name") or cfg.get("name") or fallback or ""
    ).strip()
  tokens = [t for t in re.split(r"[^A-Za-z0-9]+", raw) if t]
  if not tokens:
    return "AetherApp"
  name = "".join(t[0].upper() + t[1:] for t in tokens)
  if name[0].isdigit():
    name = "App" + name
  if name in _RESERVED_APPLE_MODULE_NAMES:
    name += "App"
  return name


def ios_entitlements_file(
    config: dict[str, Any] | None, app_name: str = ""
) -> str:
  """Returns the iOS entitlements filename for the app (e.g. `ThreeLiveStudio.entitlements`)."""
  return f"{app_product_name(config, app_name, platform='ios')}.entitlements"


def stage_apple_app_entry(dest_apple: str, product_name: str) -> None:
  """Renames the template `Sources/AetherApp.swift` `@main` entrypoint to `<ProductName>App.swift`."""
  if not product_name or product_name == "AetherApp":
    return
  sources_dir = os.path.join(dest_apple, "Sources")
  template_entry = os.path.join(sources_dir, "AetherApp.swift")
  if not os.path.isfile(template_entry):
    return
  struct_name = (
      product_name if product_name.endswith("App") else f"{product_name}App"
  )
  target_entry = os.path.join(sources_dir, f"{struct_name}.swift")
  try:
    with open(template_entry, "r", encoding="utf-8") as f:
      content = f.read()
    updated = re.sub(
        r"\bstruct\s+AetherApp\b", f"struct {struct_name}", content, count=1
    )
    with open(target_entry, "w", encoding="utf-8") as f:
      f.write(updated)
    if os.path.normpath(target_entry) != os.path.normpath(template_entry):
      os.remove(template_entry)
  except OSError as e:
    print(f"⚠️ Warning: Failed to rename Apple app entry: {e}")


def stage_ios_xcodeproj(
    dest_ios: str,
    config: dict[str, Any],
    app_name: str,
    packages: list[Any] | None = None,
    scripting_enabled: bool = True,
) -> str:
  """Generates `<ProductName>.xcodeproj/project.pbxproj` and `<ProductName>.xcscheme`.

  Produces a self-contained Xcode project with a `<ProductName>` iOS Application
  target (`com.apple.product-type.application`) plus static module targets for
  `AetherUXSdk` and `aether_client_core_shared`, so opening
  `<ProductName>.xcodeproj` in Xcode supports Simulator runs, device debugging,
  and `Product -> Archive` for App Store Connect.

  Args:
    dest_ios: Staged iOS harness directory.
    config: Parsed `aether_app_config.json` dictionary.
    app_name: Fallback application name.
    packages: Resolved native view packages to wire into Xcode SPM dependencies.
    scripting_enabled: Whether the full or lean core library is linked.

  Returns:
    Path to the generated `project.pbxproj` file.
  """
  product_name = app_product_name(config, app_name, platform="ios")
  ios_cfg = config.get("ios") if isinstance(config.get("ios"), dict) else {}
  bundle_id = str(
      ios_cfg.get("bundle_id") or config.get("bundle_id") or ""
  ).strip()
  if not bundle_id:
    plist_path = os.path.join(dest_ios, "Info.plist")
    if os.path.isfile(plist_path):
      try:
        with open(plist_path, "r", encoding="utf-8") as f:
          m = re.search(
              r"<key>CFBundleIdentifier</key>\s*<string>([^<]+)</string>",
              f.read(),
          )
          if m:
            bundle_id = m.group(1).strip()
      except OSError:
        pass
  bundle_id = bundle_id or "dev.aetherux.app"
  app_version = str(config.get("version") or "1.0").strip() or "1.0"
  raw_build_num = (
      ios_cfg.get("build_number")
      or config.get("build_number")
      or config.get("version_code")
      or "1"
  )
  build_number = str(raw_build_num).strip() or "1"
  team_id = str(ios_cfg.get("team_id") or config.get("team_id") or "").strip()
  core_lib_name = (
      "aether_client_core_shared"
      if scripting_enabled
      else "aether_client_core_shared_lean"
  )

  def _collect_swift_files(rel_root: str) -> list[str]:
    abs_root = os.path.join(dest_ios, rel_root)
    if not os.path.isdir(abs_root):
      return []
    found: list[str] = []
    for root, _, files in os.walk(abs_root):
      for fname in sorted(files):
        if fname.endswith(".swift"):
          rel = os.path.relpath(os.path.join(root, fname), dest_ios).replace(
              os.sep, "/"
          )
          found.append(rel)
    return sorted(found)

  app_sources = _collect_swift_files("Sources")
  sdk_sources = _collect_swift_files("SDK/AetherUXSdk")
  core_sources = _collect_swift_files("SDK/aether_client_core_shared")

  file_refs: list[str] = []
  build_files: list[str] = []
  root_children: list[str] = []

  def _add_source_files(
      target_tag: str, rel_paths: list[str]
  ) -> tuple[list[str], list[str]]:
    f_ids: list[str] = []
    b_ids: list[str] = []
    for rel in rel_paths:
      fid = _pbx_id(f"fileref:{rel}")
      bid = _pbx_id(f"buildfile:{target_tag}:{rel}")
      name = os.path.basename(rel)
      file_refs.append(
          f"\t\t{fid} /* {name} */ = {{isa = PBXFileReference; "
          f'lastKnownFileType = sourcecode.swift; name = "{name}"; '
          f'path = "{rel}"; sourceTree = "<group>"; }};'
      )
      build_files.append(
          f"\t\t{bid} /* {name} in Sources */ = {{isa = PBXBuildFile; "
          f"fileRef = {fid} /* {name} */; }};"
      )
      f_ids.append(f"{fid} /* {name} */")
      b_ids.append(f"{bid} /* {name} in Sources */")
    return f_ids, b_ids

  app_f_ids, app_b_ids = _add_source_files(product_name, app_sources)
  sdk_f_ids, sdk_b_ids = _add_source_files("AetherUXSdk", sdk_sources)
  core_f_ids, core_b_ids = _add_source_files(
      "aether_client_core_shared", core_sources
  )

  resource_b_ids: list[str] = []
  for res_rel, res_type in [
      ("Assets.xcassets", "folder.assetcatalog"),
      ("PrivacyInfo.xcprivacy", "text.xml"),
  ]:
    if os.path.exists(os.path.join(dest_ios, res_rel)):
      fid = _pbx_id(f"fileref:{res_rel}")
      bid = _pbx_id(f"buildfile:{product_name}:{res_rel}")
      file_refs.append(
          f"\t\t{fid} /* {res_rel} */ = {{isa = PBXFileReference; "
          f'lastKnownFileType = {res_type}; path = "{res_rel}"; '
          'sourceTree = "<group>"; };'
      )
      build_files.append(
          f"\t\t{bid} /* {res_rel} in Resources */ = {{isa = PBXBuildFile; "
          f"fileRef = {fid} /* {res_rel} */; }};"
      )
      root_children.append(f"{fid} /* {res_rel} */")
      resource_b_ids.append(f"{bid} /* {res_rel} in Resources */")

  # Add each top-level entry inside `Resources/` individually to Copy Bundle
  # Resources rather than adding `Resources` itself as a folder reference.
  # A top-level `<ProductName>.app/Resources/` folder in a shallow iOS bundle causes
  # CoreFoundation (`_CFBundleGetBundleVersionForURL`) to classify the bundle as
  # `_CFBundleVersionOldStyleResources` (version 0) instead of flat (version 3),
  # which makes `/usr/bin/codesign` apply the `^Resources/` + `^[^/]+$ {nested}`
  # ruleset and fail with `code object is not signed at all` on `AppIcon*.png`.
  res_f_ids: list[str] = []
  res_root = os.path.join(dest_ios, "Resources")
  reserved_bundle_dirs = {"resources", "contents", "support files", "versions"}
  if os.path.isdir(res_root):
    for entry in sorted(os.listdir(res_root)):
      if entry.startswith(".") or entry.lower() in reserved_bundle_dirs:
        continue
      entry_abs = os.path.join(res_root, entry)
      rel = f"Resources/{entry}"
      if os.path.isdir(entry_abs):
        res_type = "folder"
      elif entry.endswith(".json"):
        res_type = "text.json"
      elif entry.endswith(".plist"):
        res_type = "text.plist.xml"
      else:
        res_type = "file"
      fid = _pbx_id(f"fileref:{rel}")
      bid = _pbx_id(f"buildfile:{product_name}:{rel}")
      file_refs.append(
          f"\t\t{fid} /* {entry} */ = {{isa = PBXFileReference; "
          f'lastKnownFileType = {res_type}; name = "{entry}"; '
          f'path = "{rel}"; sourceTree = "<group>"; }};'
      )
      build_files.append(
          f"\t\t{bid} /* {entry} in Resources */ = {{isa = PBXBuildFile; "
          f"fileRef = {fid} /* {entry} */; }};"
      )
      res_f_ids.append(f"{fid} /* {entry} */")
      resource_b_ids.append(f"{bid} /* {entry} in Resources */")

  entitlements_file = ios_entitlements_file(config, app_name)
  if not os.path.exists(
      os.path.join(dest_ios, entitlements_file)
  ) and os.path.exists(os.path.join(dest_ios, IOS_ENTITLEMENTS_FILE)):
    entitlements_file = IOS_ENTITLEMENTS_FILE

  for meta_rel in ["Info.plist", entitlements_file]:
    if os.path.exists(os.path.join(dest_ios, meta_rel)):
      fid = _pbx_id(f"fileref:{meta_rel}")
      file_refs.append(
          f"\t\t{fid} /* {meta_rel} */ = {{isa = PBXFileReference; "
          f'lastKnownFileType = text.plist.xml; path = "{meta_rel}"; '
          'sourceTree = "<group>"; };'
      )
      root_children.append(f"{fid} /* {meta_rel} */")

  # Product references and static library framework links
  app_prod_id = _pbx_id(f"product:{product_name}.app")
  sdk_prod_id = _pbx_id("product:libAetherUXSdk.a")
  core_prod_id = _pbx_id("product:libaether_client_core_shared_swift.a")
  file_refs.extend([
      (
          f"\t\t{app_prod_id} /* {product_name}.app */ = {{isa ="
          " PBXFileReference; explicitFileType = wrapper.application;"
          f" includeInIndex = 0; path = {product_name}.app; sourceTree ="
          " BUILT_PRODUCTS_DIR; };"
      ),
      (
          f"\t\t{sdk_prod_id} /* libAetherUXSdk.a */ = {{isa ="
          " PBXFileReference; explicitFileType = archive.ar; includeInIndex ="
          " 0; path = libAetherUXSdk.a; sourceTree = BUILT_PRODUCTS_DIR; };"
      ),
      (
          f"\t\t{core_prod_id} /* libaether_client_core_shared_swift.a */ = "
          "{isa = PBXFileReference; explicitFileType = archive.ar; "
          "includeInIndex = 0; path = libaether_client_core_shared_swift.a; "
          "sourceTree = BUILT_PRODUCTS_DIR; };"
      ),
  ])

  sdk_fw_bid = _pbx_id(f"buildfile:{product_name}:libAetherUXSdk.a")
  core_fw_bid = _pbx_id(
      f"buildfile:{product_name}:libaether_client_core_shared_swift.a"
  )
  build_files.extend([
      (
          f"\t\t{sdk_fw_bid} /* libAetherUXSdk.a in Frameworks */ = {{isa ="
          f" PBXBuildFile; fileRef = {sdk_prod_id} /* libAetherUXSdk.a */; }};"
      ),
      (
          f"\t\t{core_fw_bid} /* libaether_client_core_shared_swift.a in"
          f" Frameworks */ = {{isa = PBXBuildFile; fileRef = {core_prod_id} /*"
          " libaether_client_core_shared_swift.a */; };"
      ),
  ])

  # Optional external SPM packages from native_views
  pkg_refs_entries: list[str] = []
  pkg_ref_ids: list[str] = []
  pkg_prod_entries: list[str] = []
  pkg_prod_ids: list[str] = []
  pkg_fw_bids: list[str] = []
  seen_spm: set[str] = set()
  for pkg in packages or []:
    if not pkg.implements("ios"):
      continue
    for dep in pkg.platform_block("ios").get("spm", []):
      source = native_view_packages.spm_source(dep)
      if source is None:
        continue
      if source[0] == "path":
        resolved = source[1]
        product = (
            dep.get("product")
            or os.path.basename(resolved.rstrip("/"))
            or pkg.component
        )
        ref_id = _pbx_id(f"spm_local:{resolved}")
        if resolved not in seen_spm:
          seen_spm.add(resolved)
          pkg_refs_entries.append(
              f'\t\t{ref_id} /* XCLocalSwiftPackageReference "{resolved}" */ ='
              " {\n\t\t\tisa ="
              " XCLocalSwiftPackageReference;\n\t\t\trelativePath ="
              f' "{resolved}";\n\t\t}};'
          )
          pkg_ref_ids.append(
              f'{ref_id} /* XCLocalSwiftPackageReference "{resolved}" */'
          )
      else:
        url = source[1]
        product = dep.get("product") or url.rstrip("/").rsplit("/", 1)[
            -1
        ].removesuffix(".git")
        ref_id = _pbx_id(f"spm_remote:{url}")
        if url not in seen_spm:
          seen_spm.add(url)
          if dep.get("exact"):
            req_block = (
                "{\n\t\t\t\tkind = exactVersion;\n"
                f'\t\t\t\tversion = "{dep["exact"]}";\n\t\t\t}}'
            )
          else:
            req_block = (
                "{\n\t\t\t\tkind = upToNextMajorVersion;\n"
                "\t\t\t\tminimumVersion ="
                f' "{dep.get("from", "1.0.0")}";\n\t\t\t}}'
            )
          pkg_refs_entries.append(
              f'\t\t{ref_id} /* XCRemoteSwiftPackageReference "{product}" */ ='
              " {\n\t\t\tisa ="
              " XCRemoteSwiftPackageReference;\n\t\t\trepositoryURL ="
              f' "{url}";\n\t\t\trequirement = {req_block};\n\t\t}};'
          )
          pkg_ref_ids.append(
              f'{ref_id} /* XCRemoteSwiftPackageReference "{product}" */'
          )
      prod_dep_id = _pbx_id(f"spm_prod:{product}")
      fw_bid = _pbx_id(f"buildfile:{product_name}:spm:{product}")
      pkg_prod_entries.append(
          f"\t\t{prod_dep_id} /* {product} */ = {{\n"
          "\t\t\tisa = XCSwiftPackageProductDependency;\n"
          f"\t\t\tpackage = {ref_id};\n"
          f'\t\t\tproductName = "{product}";\n'
          "\t\t};"
      )
      pkg_prod_ids.append(f"{prod_dep_id} /* {product} */")
      build_files.append(
          f"\t\t{fw_bid} /* {product} in Frameworks */ = {{isa = PBXBuildFile; "
          f"productRef = {prod_dep_id} /* {product} */; }};"
      )
      pkg_fw_bids.append(f"{fw_bid} /* {product} in Frameworks */")

  main_group_id = _pbx_id("group:main")
  sources_group_id = _pbx_id("group:Sources")
  sdk_group_id = _pbx_id("group:SDK")
  resources_group_id = _pbx_id("group:Resources")
  products_group_id = _pbx_id("group:Products")

  app_target_id = _pbx_id(f"target:{product_name}")
  sdk_target_id = _pbx_id("target:AetherUXSdk")
  core_target_id = _pbx_id("target:aether_client_core_shared")

  app_sources_phase = _pbx_id(f"phase:{product_name}:Sources")
  app_fw_phase = _pbx_id(f"phase:{product_name}:Frameworks")
  app_res_phase = _pbx_id(f"phase:{product_name}:Resources")
  sdk_sources_phase = _pbx_id("phase:AetherUXSdk:Sources")
  core_sources_phase = _pbx_id("phase:aether_client_core_shared:Sources")

  dep_app_to_sdk = _pbx_id(f"dep:{product_name}->AetherUXSdk")
  proxy_app_to_sdk = _pbx_id(f"proxy:{product_name}->AetherUXSdk")
  dep_app_to_core = _pbx_id(f"dep:{product_name}->aether_client_core_shared")
  proxy_app_to_core = _pbx_id(f"proxy:{product_name}->aether_client_core_shared")
  dep_sdk_to_core = _pbx_id("dep:AetherUXSdk->aether_client_core_shared")
  proxy_sdk_to_core = _pbx_id("proxy:AetherUXSdk->aether_client_core_shared")

  proj_id = _pbx_id(f"project:{product_name}")
  proj_cfg_list = _pbx_id("cfglist:project")
  proj_debug_cfg = _pbx_id("cfg:project:Debug")
  proj_release_cfg = _pbx_id("cfg:project:Release")

  app_cfg_list = _pbx_id(f"cfglist:{product_name}")
  app_debug_cfg = _pbx_id(f"cfg:{product_name}:Debug")
  app_release_cfg = _pbx_id(f"cfg:{product_name}:Release")

  sdk_cfg_list = _pbx_id("cfglist:AetherUXSdk")
  sdk_debug_cfg = _pbx_id("cfg:AetherUXSdk:Debug")
  sdk_release_cfg = _pbx_id("cfg:AetherUXSdk:Release")

  core_cfg_list = _pbx_id("cfglist:aether_client_core_shared")
  core_debug_cfg = _pbx_id("cfg:aether_client_core_shared:Debug")
  core_release_cfg = _pbx_id("cfg:aether_client_core_shared:Release")

  entitlements_line = ""
  if os.path.exists(os.path.join(dest_ios, entitlements_file)):
    entitlements_line = (
        f"\t\t\t\tCODE_SIGN_ENTITLEMENTS = {entitlements_file};\n"
    )
  team_line = f'\t\t\t\tDEVELOPMENT_TEAM = "{team_id}";\n' if team_id else ""

  def _fmt_list(items: list[str], indent: str = "\t\t\t\t") -> str:
    return "\n".join(f"{indent}{item}," for item in items)

  pbxproj = f"""// !$*UTF8*$!
{{
\tarchiveVersion = 1;
\tclasses = {{
\t}};
\tobjectVersion = 56;
\tobjects = {{

/* Begin PBXBuildFile section */
{chr(10).join(build_files)}
/* End PBXBuildFile section */

/* Begin PBXContainerItemProxy section */
\t\t{proxy_app_to_sdk} /* PBXContainerItemProxy */ = {{
\t\t\tisa = PBXContainerItemProxy;
\t\t\tcontainerPortal = {proj_id} /* Project object */;
\t\t\tproxyType = 1;
\t\t\tremoteGlobalIDString = {sdk_target_id};
\t\t\tremoteInfo = AetherUXSdk;
\t\t}};
\t\t{proxy_app_to_core} /* PBXContainerItemProxy */ = {{
\t\t\tisa = PBXContainerItemProxy;
\t\t\tcontainerPortal = {proj_id} /* Project object */;
\t\t\tproxyType = 1;
\t\t\tremoteGlobalIDString = {core_target_id};
\t\t\tremoteInfo = aether_client_core_shared;
\t\t}};
\t\t{proxy_sdk_to_core} /* PBXContainerItemProxy */ = {{
\t\t\tisa = PBXContainerItemProxy;
\t\t\tcontainerPortal = {proj_id} /* Project object */;
\t\t\tproxyType = 1;
\t\t\tremoteGlobalIDString = {core_target_id};
\t\t\tremoteInfo = aether_client_core_shared;
\t\t}};
/* End PBXContainerItemProxy section */

/* Begin PBXFileReference section */
{chr(10).join(file_refs)}
/* End PBXFileReference section */

/* Begin PBXFrameworksBuildPhase section */
\t\t{app_fw_phase} /* Frameworks */ = {{
\t\t\tisa = PBXFrameworksBuildPhase;
\t\t\tbuildActionMask = 2147483647;
\t\t\tfiles = (
\t\t\t\t{sdk_fw_bid} /* libAetherUXSdk.a in Frameworks */,
\t\t\t\t{core_fw_bid} /* libaether_client_core_shared_swift.a in Frameworks */,
{_fmt_list(pkg_fw_bids)}
\t\t\t);
\t\t\trunOnlyForDeploymentPostprocessing = 0;
\t\t}};
/* End PBXFrameworksBuildPhase section */

/* Begin PBXGroup section */
\t\t{main_group_id} = {{
\t\t\tisa = PBXGroup;
\t\t\tchildren = (
\t\t\t\t{sources_group_id} /* Sources */,
\t\t\t\t{sdk_group_id} /* SDK */,
\t\t\t\t{resources_group_id} /* Resources */,
{_fmt_list(root_children)}
\t\t\t\t{products_group_id} /* Products */,
\t\t\t);
\t\t\tsourceTree = "<group>";
\t\t}};
\t\t{sources_group_id} /* Sources */ = {{
\t\t\tisa = PBXGroup;
\t\t\tchildren = (
{_fmt_list(app_f_ids)}
\t\t\t);
\t\t\tname = Sources;
\t\t\tsourceTree = "<group>";
\t\t}};
\t\t{sdk_group_id} /* SDK */ = {{
\t\t\tisa = PBXGroup;
\t\t\tchildren = (
{_fmt_list(sdk_f_ids + core_f_ids)}
\t\t\t);
\t\t\tname = SDK;
\t\t\tsourceTree = "<group>";
\t\t}};
\t\t{resources_group_id} /* Resources */ = {{
\t\t\tisa = PBXGroup;
\t\t\tchildren = (
{_fmt_list(res_f_ids)}
\t\t\t);
\t\t\tname = Resources;
\t\t\tsourceTree = "<group>";
\t\t}};
\t\t{products_group_id} /* Products */ = {{
\t\t\tisa = PBXGroup;
\t\t\tchildren = (
\t\t\t\t{app_prod_id} /* {product_name}.app */,
\t\t\t\t{sdk_prod_id} /* libAetherUXSdk.a */,
\t\t\t\t{core_prod_id} /* libaether_client_core_shared_swift.a */,
\t\t\t);
\t\t\tname = Products;
\t\t\tsourceTree = "<group>";
\t\t}};
/* End PBXGroup section */

/* Begin PBXNativeTarget section */
\t\t{app_target_id} /* {product_name} */ = {{
\t\t\tisa = PBXNativeTarget;
\t\t\tbuildConfigurationList = {app_cfg_list} /* Build configuration list for PBXNativeTarget "{product_name}" */;
\t\t\tbuildPhases = (
\t\t\t\t{app_sources_phase} /* Sources */,
\t\t\t\t{app_fw_phase} /* Frameworks */,
\t\t\t\t{app_res_phase} /* Resources */,
\t\t\t);
\t\t\tbuildRules = (
\t\t\t);
\t\t\tdependencies = (
\t\t\t\t{dep_app_to_sdk} /* PBXTargetDependency */,
\t\t\t\t{dep_app_to_core} /* PBXTargetDependency */,
\t\t\t);
\t\t\tname = {product_name};
\t\t\tpackageProductDependencies = (
{_fmt_list(pkg_prod_ids)}
\t\t\t);
\t\t\tproductName = {product_name};
\t\t\tproductReference = {app_prod_id} /* {product_name}.app */;
\t\t\tproductType = "com.apple.product-type.application";
\t\t}};
\t\t{sdk_target_id} /* AetherUXSdk */ = {{
\t\t\tisa = PBXNativeTarget;
\t\t\tbuildConfigurationList = {sdk_cfg_list} /* Build configuration list for PBXNativeTarget "AetherUXSdk" */;
\t\t\tbuildPhases = (
\t\t\t\t{sdk_sources_phase} /* Sources */,
\t\t\t);
\t\t\tbuildRules = (
\t\t\t);
\t\t\tdependencies = (
\t\t\t\t{dep_sdk_to_core} /* PBXTargetDependency */,
\t\t\t);
\t\t\tname = AetherUXSdk;
\t\t\tproductName = AetherUXSdk;
\t\t\tproductReference = {sdk_prod_id} /* libAetherUXSdk.a */;
\t\t\tproductType = "com.apple.product-type.library.static";
\t\t}};
\t\t{core_target_id} /* aether_client_core_shared */ = {{
\t\t\tisa = PBXNativeTarget;
\t\t\tbuildConfigurationList = {core_cfg_list} /* Build configuration list for PBXNativeTarget "aether_client_core_shared" */;
\t\t\tbuildPhases = (
\t\t\t\t{core_sources_phase} /* Sources */,
\t\t\t);
\t\t\tbuildRules = (
\t\t\t);
\t\t\tdependencies = (
\t\t\t);
\t\t\tname = aether_client_core_shared;
\t\t\tproductName = aether_client_core_shared_swift;
\t\t\tproductReference = {core_prod_id} /* libaether_client_core_shared_swift.a */;
\t\t\tproductType = "com.apple.product-type.library.static";
\t\t}};
/* End PBXNativeTarget section */

/* Begin PBXProject section */
\t\t{proj_id} /* Project object */ = {{
\t\t\tisa = PBXProject;
\t\t\tattributes = {{
\t\t\t\tBuildIndependentTargetsInParallel = 1;
\t\t\t\tLastSwiftUpdateCheck = 1500;
\t\t\t\tLastUpgradeCheck = 1500;
\t\t\t}};
\t\t\tbuildConfigurationList = {proj_cfg_list} /* Build configuration list for PBXProject "{product_name}" */;
\t\t\tcompatibilityVersion = "Xcode 14.0";
\t\t\tdevelopmentRegion = en;
\t\t\thasScannedForEncodings = 0;
\t\t\tknownRegions = (
\t\t\t\ten,
\t\t\t\tBase,
\t\t\t);
\t\t\tmainGroup = {main_group_id};
\t\t\tpackageReferences = (
{_fmt_list(pkg_ref_ids)}
\t\t\t);
\t\t\tproductRefGroup = {products_group_id} /* Products */;
\t\t\tprojectDirPath = "";
\t\t\tprojectRoot = "";
\t\t\ttargets = (
\t\t\t\t{app_target_id} /* {product_name} */,
\t\t\t\t{sdk_target_id} /* AetherUXSdk */,
\t\t\t\t{core_target_id} /* aether_client_core_shared */,
\t\t\t);
\t\t}};
/* End PBXProject section */

/* Begin PBXResourcesBuildPhase section */
\t\t{app_res_phase} /* Resources */ = {{
\t\t\tisa = PBXResourcesBuildPhase;
\t\t\tbuildActionMask = 2147483647;
\t\t\tfiles = (
{_fmt_list(resource_b_ids)}
\t\t\t);
\t\t\trunOnlyForDeploymentPostprocessing = 0;
\t\t}};
/* End PBXResourcesBuildPhase section */

/* Begin PBXSourcesBuildPhase section */
\t\t{app_sources_phase} /* Sources */ = {{
\t\t\tisa = PBXSourcesBuildPhase;
\t\t\tbuildActionMask = 2147483647;
\t\t\tfiles = (
{_fmt_list(app_b_ids)}
\t\t\t);
\t\t\trunOnlyForDeploymentPostprocessing = 0;
\t\t}};
\t\t{sdk_sources_phase} /* Sources */ = {{
\t\t\tisa = PBXSourcesBuildPhase;
\t\t\tbuildActionMask = 2147483647;
\t\t\tfiles = (
{_fmt_list(sdk_b_ids)}
\t\t\t);
\t\t\trunOnlyForDeploymentPostprocessing = 0;
\t\t}};
\t\t{core_sources_phase} /* Sources */ = {{
\t\t\tisa = PBXSourcesBuildPhase;
\t\t\tbuildActionMask = 2147483647;
\t\t\tfiles = (
{_fmt_list(core_b_ids)}
\t\t\t);
\t\t\trunOnlyForDeploymentPostprocessing = 0;
\t\t}};
/* End PBXSourcesBuildPhase section */

/* Begin PBXTargetDependency section */
\t\t{dep_app_to_sdk} /* PBXTargetDependency */ = {{
\t\t\tisa = PBXTargetDependency;
\t\t\ttarget = {sdk_target_id} /* AetherUXSdk */;
\t\t\ttargetProxy = {proxy_app_to_sdk} /* PBXContainerItemProxy */;
\t\t}};
\t\t{dep_app_to_core} /* PBXTargetDependency */ = {{
\t\t\tisa = PBXTargetDependency;
\t\t\ttarget = {core_target_id} /* aether_client_core_shared */;
\t\t\ttargetProxy = {proxy_app_to_core} /* PBXContainerItemProxy */;
\t\t}};
\t\t{dep_sdk_to_core} /* PBXTargetDependency */ = {{
\t\t\tisa = PBXTargetDependency;
\t\t\ttarget = {core_target_id} /* aether_client_core_shared */;
\t\t\ttargetProxy = {proxy_sdk_to_core} /* PBXContainerItemProxy */;
\t\t}};
/* End PBXTargetDependency section */

/* Begin XCBuildConfiguration section */
\t\t{proj_debug_cfg} /* Debug */ = {{
\t\t\tisa = XCBuildConfiguration;
\t\t\tbuildSettings = {{
\t\t\t\tALWAYS_SEARCH_USER_PATHS = NO;
\t\t\t\tCLANG_ENABLE_MODULES = YES;
\t\t\t\tCLANG_ENABLE_OBJC_ARC = YES;
\t\t\t\tHEADER_SEARCH_PATHS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"$(SRCROOT)/SDK/aether_client_core_sharedFFI/include",
\t\t\t\t);
\t\t\t\tIPHONEOS_DEPLOYMENT_TARGET = 18.0;
\t\t\t\tONLY_ACTIVE_ARCH = YES;
\t\t\t\tSDKROOT = iphoneos;
\t\t\t\tSWIFT_ACTIVE_COMPILATION_CONDITIONS = DEBUG;
\t\t\t\tSWIFT_INCLUDE_PATHS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"$(SRCROOT)/SDK/aether_client_core_sharedFFI/include",
\t\t\t\t);
\t\t\t\tSWIFT_OPTIMIZATION_LEVEL = "-Onone";
\t\t\t\tSWIFT_VERSION = 5.0;
\t\t\t}};
\t\t\tname = Debug;
\t\t}};
\t\t{proj_release_cfg} /* Release */ = {{
\t\t\tisa = XCBuildConfiguration;
\t\t\tbuildSettings = {{
\t\t\t\tALWAYS_SEARCH_USER_PATHS = NO;
\t\t\t\tCLANG_ENABLE_MODULES = YES;
\t\t\t\tCLANG_ENABLE_OBJC_ARC = YES;
\t\t\t\tHEADER_SEARCH_PATHS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"$(SRCROOT)/SDK/aether_client_core_sharedFFI/include",
\t\t\t\t);
\t\t\t\tIPHONEOS_DEPLOYMENT_TARGET = 18.0;
\t\t\t\tSDKROOT = iphoneos;
\t\t\t\tSWIFT_COMPILATION_MODE = wholemodule;
\t\t\t\tSWIFT_INCLUDE_PATHS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"$(SRCROOT)/SDK/aether_client_core_sharedFFI/include",
\t\t\t\t);
\t\t\t\tSWIFT_OPTIMIZATION_LEVEL = "-O";
\t\t\t\tSWIFT_VERSION = 5.0;
\t\t\t\tVALIDATE_PRODUCT = YES;
\t\t\t}};
\t\t\tname = Release;
\t\t}};
\t\t{app_debug_cfg} /* Debug */ = {{
\t\t\tisa = XCBuildConfiguration;
\t\t\tbuildSettings = {{
\t\t\t\tASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;
{entitlements_line}\t\t\t\tCODE_SIGN_STYLE = Automatic;
\t\t\t\tCURRENT_PROJECT_VERSION = "{build_number}";
{team_line}\t\t\t\tGENERATE_INFOPLIST_FILE = NO;
\t\t\t\tINFOPLIST_FILE = Info.plist;
\t\t\t\tLD_RUNPATH_SEARCH_PATHS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"@executable_path/Frameworks",
\t\t\t\t);
\t\t\t\tLIBRARY_SEARCH_PATHS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"$(SRCROOT)/Frameworks$(EFFECTIVE_PLATFORM_NAME)",
\t\t\t\t\t"$(SRCROOT)/Frameworks",
\t\t\t\t);
\t\t\t\tMARKETING_VERSION = "{app_version}";
\t\t\t\tOTHER_LDFLAGS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"-l{core_lib_name}",
\t\t\t\t\t"-lc++",
\t\t\t\t\t"-lsqlite3",
\t\t\t\t);
\t\t\t\tPRODUCT_BUNDLE_IDENTIFIER = "{bundle_id}";
\t\t\t\tPRODUCT_NAME = "$(TARGET_NAME)";
\t\t\t\tTARGETED_DEVICE_FAMILY = "1,2";
\t\t\t}};
\t\t\tname = Debug;
\t\t}};
\t\t{app_release_cfg} /* Release */ = {{
\t\t\tisa = XCBuildConfiguration;
\t\t\tbuildSettings = {{
\t\t\t\tASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;
{entitlements_line}\t\t\t\tCODE_SIGN_STYLE = Automatic;
\t\t\t\tCURRENT_PROJECT_VERSION = "{build_number}";
{team_line}\t\t\t\tGENERATE_INFOPLIST_FILE = NO;
\t\t\t\tINFOPLIST_FILE = Info.plist;
\t\t\t\tLD_RUNPATH_SEARCH_PATHS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"@executable_path/Frameworks",
\t\t\t\t);
\t\t\t\tLIBRARY_SEARCH_PATHS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"$(SRCROOT)/Frameworks$(EFFECTIVE_PLATFORM_NAME)",
\t\t\t\t\t"$(SRCROOT)/Frameworks",
\t\t\t\t);
\t\t\t\tMARKETING_VERSION = "{app_version}";
\t\t\t\tOTHER_LDFLAGS = (
\t\t\t\t\t"$(inherited)",
\t\t\t\t\t"-l{core_lib_name}",
\t\t\t\t\t"-lc++",
\t\t\t\t\t"-lsqlite3",
\t\t\t\t);
\t\t\t\tPRODUCT_BUNDLE_IDENTIFIER = "{bundle_id}";
\t\t\t\tPRODUCT_NAME = "$(TARGET_NAME)";
\t\t\t\tTARGETED_DEVICE_FAMILY = "1,2";
\t\t\t}};
\t\t\tname = Release;
\t\t}};
\t\t{sdk_debug_cfg} /* Debug */ = {{
\t\t\tisa = XCBuildConfiguration;
\t\t\tbuildSettings = {{
\t\t\t\tDEFINES_MODULE = YES;
\t\t\t\tPRODUCT_MODULE_NAME = AetherUXSdk;
\t\t\t\tPRODUCT_NAME = AetherUXSdk;
\t\t\t\tSKIP_INSTALL = YES;
\t\t\t}};
\t\t\tname = Debug;
\t\t}};
\t\t{sdk_release_cfg} /* Release */ = {{
\t\t\tisa = XCBuildConfiguration;
\t\t\tbuildSettings = {{
\t\t\t\tDEFINES_MODULE = YES;
\t\t\t\tPRODUCT_MODULE_NAME = AetherUXSdk;
\t\t\t\tPRODUCT_NAME = AetherUXSdk;
\t\t\t\tSKIP_INSTALL = YES;
\t\t\t}};
\t\t\tname = Release;
\t\t}};
\t\t{core_debug_cfg} /* Debug */ = {{
\t\t\tisa = XCBuildConfiguration;
\t\t\tbuildSettings = {{
\t\t\t\tDEFINES_MODULE = YES;
\t\t\t\tPRODUCT_MODULE_NAME = aether_client_core_shared;
\t\t\t\tPRODUCT_NAME = aether_client_core_shared_swift;
\t\t\t\tSKIP_INSTALL = YES;
\t\t\t}};
\t\t\tname = Debug;
\t\t}};
\t\t{core_release_cfg} /* Release */ = {{
\t\t\tisa = XCBuildConfiguration;
\t\t\tbuildSettings = {{
\t\t\t\tDEFINES_MODULE = YES;
\t\t\t\tPRODUCT_MODULE_NAME = aether_client_core_shared;
\t\t\t\tPRODUCT_NAME = aether_client_core_shared_swift;
\t\t\t\tSKIP_INSTALL = YES;
\t\t\t}};
\t\t\tname = Release;
\t\t}};
/* End XCBuildConfiguration section */

/* Begin XCConfigurationList section */
\t\t{proj_cfg_list} /* Build configuration list for PBXProject "{product_name}" */ = {{
\t\t\tisa = XCConfigurationList;
\t\t\tbuildConfigurations = (
\t\t\t\t{proj_debug_cfg} /* Debug */,
\t\t\t\t{proj_release_cfg} /* Release */,
\t\t\t);
\t\t\tdefaultConfigurationIsVisible = 0;
\t\t\tdefaultConfigurationName = Release;
\t\t}};
\t\t{app_cfg_list} /* Build configuration list for PBXNativeTarget "{product_name}" */ = {{
\t\t\tisa = XCConfigurationList;
\t\t\tbuildConfigurations = (
\t\t\t\t{app_debug_cfg} /* Debug */,
\t\t\t\t{app_release_cfg} /* Release */,
\t\t\t);
\t\t\tdefaultConfigurationIsVisible = 0;
\t\t\tdefaultConfigurationName = Release;
\t\t}};
\t\t{sdk_cfg_list} /* Build configuration list for PBXNativeTarget "AetherUXSdk" */ = {{
\t\t\tisa = XCConfigurationList;
\t\t\tbuildConfigurations = (
\t\t\t\t{sdk_debug_cfg} /* Debug */,
\t\t\t\t{sdk_release_cfg} /* Release */,
\t\t\t);
\t\t\tdefaultConfigurationIsVisible = 0;
\t\t\tdefaultConfigurationName = Release;
\t\t}};
\t\t{core_cfg_list} /* Build configuration list for PBXNativeTarget "aether_client_core_shared" */ = {{
\t\t\tisa = XCConfigurationList;
\t\t\tbuildConfigurations = (
\t\t\t\t{core_debug_cfg} /* Debug */,
\t\t\t\t{core_release_cfg} /* Release */,
\t\t\t);
\t\t\tdefaultConfigurationIsVisible = 0;
\t\t\tdefaultConfigurationName = Release;
\t\t}};
/* End XCConfigurationList section */
"""
  if pkg_refs_entries:
    pbxproj += (
        "\n/* Begin XCLocalSwiftPackageReference /"
        " XCRemoteSwiftPackageReference section */\n"
        + "\n".join(pkg_refs_entries)
        + "\n/* End XCLocalSwiftPackageReference /"
        " XCRemoteSwiftPackageReference section */\n"
    )
  if pkg_prod_entries:
    pbxproj += (
        "\n/* Begin XCSwiftPackageProductDependency section */\n"
        + "\n".join(pkg_prod_entries)
        + "\n/* End XCSwiftPackageProductDependency section */\n"
    )
  pbxproj += f"""\t}};
\trootObject = {proj_id} /* Project object */;
}}
"""

  if product_name != "AetherApp":
    stale_xcodeproj = os.path.join(dest_ios, "AetherApp.xcodeproj")
    if os.path.isdir(stale_xcodeproj):
      _make_tree_writable(stale_xcodeproj)
      shutil.rmtree(stale_xcodeproj, ignore_errors=True)

  xcodeproj_dir = os.path.join(dest_ios, f"{product_name}.xcodeproj")
  os.makedirs(xcodeproj_dir, exist_ok=True)
  pbxproj_path = os.path.join(xcodeproj_dir, "project.pbxproj")
  with open(pbxproj_path, "w", encoding="utf-8") as f:
    f.write(pbxproj)

  schemes_dir = os.path.join(xcodeproj_dir, "xcshareddata", "xcschemes")
  os.makedirs(schemes_dir, exist_ok=True)
  xcscheme = f"""<?xml version="1.0" encoding="UTF-8"?>
<Scheme
   LastUpgradeVersion = "1500"
   version = "1.7">
   <BuildAction
      parallelizeBuildables = "YES"
      buildImplicitDependencies = "YES">
      <BuildActionEntries>
         <BuildActionEntry
            buildForTesting = "YES"
            buildForRunning = "YES"
            buildForProfiling = "YES"
            buildForArchiving = "YES"
            buildForAnalyzing = "YES">
            <BuildableReference
               BuildableIdentifier = "primary"
               BlueprintIdentifier = "{app_target_id}"
               BuildableName = "{product_name}.app"
               BlueprintName = "{product_name}"
               ReferencedContainer = "container:{product_name}.xcodeproj">
            </BuildableReference>
         </BuildActionEntry>
      </BuildActionEntries>
   </BuildAction>
   <LaunchAction
      buildConfiguration = "Debug"
      selectedDebuggerIdentifier = "Xcode.DebuggerFoundation.Debugger.LLDB"
      selectedLauncherIdentifier = "Xcode.DebuggerFoundation.Launcher.LLDB"
      launchStyle = "0"
      useCustomWorkingDirectory = "NO"
      ignoresPersistentStateOnLaunch = "NO"
      debugDocumentVersioning = "YES"
      debugServiceExtension = "internal"
      allowLocationSimulation = "YES">
      <BuildableProductRunnable
         runnableDebuggingMode = "0">
         <BuildableReference
            BuildableIdentifier = "primary"
            BlueprintIdentifier = "{app_target_id}"
            BuildableName = "{product_name}.app"
            BlueprintName = "{product_name}"
            ReferencedContainer = "container:{product_name}.xcodeproj">
         </BuildableReference>
      </BuildableProductRunnable>
   </LaunchAction>
   <ProfileAction
      buildConfiguration = "Release"
      shouldUseLaunchSchemeArgsEnv = "YES"
      savedToolIdentifier = ""
      useCustomWorkingDirectory = "NO"
      debugDocumentVersioning = "YES">
      <BuildableProductRunnable
         runnableDebuggingMode = "0">
         <BuildableReference
            BuildableIdentifier = "primary"
            BlueprintIdentifier = "{app_target_id}"
            BuildableName = "{product_name}.app"
            BlueprintName = "{product_name}"
            ReferencedContainer = "container:{product_name}.xcodeproj">
         </BuildableReference>
      </BuildableProductRunnable>
   </ProfileAction>
   <AnalyzeAction
      buildConfiguration = "Debug">
   </AnalyzeAction>
   <ArchiveAction
      buildConfiguration = "Release"
      revealArchiveInOrganizer = "YES">
   </ArchiveAction>
</Scheme>
"""
  with open(
      os.path.join(schemes_dir, f"{product_name}.xcscheme"),
      "w",
      encoding="utf-8",
  ) as f:
    f.write(xcscheme)
  return pbxproj_path


def stage_ios_native_views_and_registry(
    abs_app_dir: str,
    dest_ios: str,
    packages: list,
    config: dict,
    app_name: str = "",
):
  """Stages each package's iOS sources and emits NativeViewsRegistry.swift."""
  ios_native_pkg_dir = os.path.join(dest_ios, "Sources", "Native")
  if os.path.exists(ios_native_pkg_dir):
    shutil.rmtree(ios_native_pkg_dir)
  os.makedirs(ios_native_pkg_dir, exist_ok=True)

  for pkg in packages:
    if not pkg.implements("ios"):
      print(f"  ⏭️  {pkg.name}: no iOS implementation (renders its fallback)")
      continue
    pkg_dir = os.path.join(ios_native_pkg_dir, _package_dir_name(pkg))
    os.makedirs(pkg_dir, exist_ok=True)
    for src in pkg.sources("ios"):
      shutil.copyfile(src, os.path.join(pkg_dir, os.path.basename(src)))
    print(f"  ✓ Bundled native view {pkg.name}@{pkg.version} ({pkg.component})")

  with open(
      os.path.join(ios_native_pkg_dir, "NativeViewsRegistry.swift"),
      "w",
      encoding="utf-8",
  ) as f:
    f.write(native_view_packages.swift_registry(packages))
  _write_stamp(
      os.path.join(dest_ios, "Resources", "aether_native_views.json"),
      packages,
      "ios",
      config,
  )
  _stage_script_modules(
      packages, "ios", os.path.join(dest_ios, "Resources"), abs_app_dir
  )
  _stage_app_assets(packages, "ios", os.path.join(dest_ios, "Resources"))
  # The packages' SPM dependencies, so an app without a package links none of its libraries.
  scripting = os.environ.get("AETHER_SCRIPTING") or config.get(
      "scripting", True
  )
  core_lib_name = (
      "aether_client_core_shared"
      if build_common.scripting_setting_enabled(scripting)
      else "aether_client_core_shared_lean"
  )
  with open(
      os.path.join(dest_ios, "Package.swift"), "w", encoding="utf-8"
  ) as f:
    f.write(
        native_view_packages.swift_package_manifest(
            packages,
            platform="ios",
            core_lib_name=core_lib_name,
            app_name=app_product_name(config, app_name, platform="ios"),
        )
    )


def stage_macos_native_views_and_registry(
    abs_app_dir: str,
    dest_macos: str,
    packages: list[Any],
    config: dict[str, Any],
    app_name: str = "",
):
  """Stages each package's macOS (or shared iOS) sources and emits NativeViewsRegistry.swift."""
  del abs_app_dir
  macos_native_pkg_dir = os.path.join(dest_macos, "Sources", "Native")
  if os.path.exists(macos_native_pkg_dir):
    shutil.rmtree(macos_native_pkg_dir)
  os.makedirs(macos_native_pkg_dir, exist_ok=True)

  for pkg in packages:
    if not pkg.implements("macos"):
      print(f"  ⏭️  {pkg.name}: no macOS implementation (renders its fallback)")
      continue
    pkg_dir = os.path.join(macos_native_pkg_dir, _package_dir_name(pkg))
    os.makedirs(pkg_dir, exist_ok=True)
    for src in pkg.sources("macos"):
      shutil.copyfile(src, os.path.join(pkg_dir, os.path.basename(src)))
    print(f"  ✓ Bundled native view {pkg.name}@{pkg.version} ({pkg.component})")

  with open(
      os.path.join(macos_native_pkg_dir, "NativeViewsRegistry.swift"),
      "w",
      encoding="utf-8",
  ) as f:
    f.write(native_view_packages.swift_registry(packages, platform="macos"))
  _write_stamp(
      os.path.join(dest_macos, "Resources", "aether_native_views.json"),
      packages,
      "macos",
      config,
  )
  _stage_app_assets(packages, "macos", os.path.join(dest_macos, "Resources"))
  scripting = os.environ.get("AETHER_SCRIPTING") or config.get(
      "scripting", True
  )
  core_lib_name = (
      "aether_client_core_shared"
      if build_common.scripting_setting_enabled(scripting)
      else "aether_client_core_shared_lean"
  )
  with open(
      os.path.join(dest_macos, "Package.swift"), "w", encoding="utf-8"
  ) as f:
    f.write(
        native_view_packages.swift_package_manifest(
            packages,
            platform="macos",
            core_lib_name=core_lib_name,
            app_name=app_product_name(config, app_name, platform="macos"),
        )
    )


def stage_ios_network_config(abs_app_dir: str, project_root: str, dest_ios: str, config: dict):
  """Extracts host/port from config and writes aether_network_config.json for iOS."""
  srv_node = config.get("server", {})
  raw_host = srv_node.get("host", "127.0.0.1")
  port = srv_node.get("port", 8080)
  if raw_host in ["0.0.0.0"]:
    host = "127.0.0.1"
  else:
    host = raw_host

  default_route = config.get("default_route", "/index")

  net_config = {
      "host": host,
      "port": port,
      "subscribe_path": "/_aether/api/v1/subscribe",
      "default_route": default_route,
      "client_version": native_view_packages.client_version_for(config, "ios"),
      "mode": route_mode(),
  }

  shutil.rmtree(
      os.path.join(dest_ios, "Sources", "Resources"), ignore_errors=True
  )
  for subpath in ["Resources", ""]:
    target_dir = os.path.join(dest_ios, subpath) if subpath else dest_ios
    if subpath:
      os.makedirs(target_dir, exist_ok=True)
    net_config_path = os.path.join(target_dir, "aether_network_config.json")
    with open(net_config_path, "w", encoding="utf-8") as f:
      json.dump(net_config, f, indent=2)


def stage_macos_network_config(
    abs_app_dir: str,
    project_root: str,
    dest_macos: str,
    config: dict[str, Any],
):
  """Extracts host/port from config and writes aether_network_config.json for macOS."""
  del abs_app_dir, project_root
  srv_node = config.get("server", {})
  raw_host = srv_node.get("host", "127.0.0.1")
  port = srv_node.get("port", 8080)
  if raw_host in ["0.0.0.0"]:
    host = "127.0.0.1"
  else:
    host = raw_host

  default_route = config.get("default_route", "/index")

  net_config = {
      "host": host,
      "port": port,
      "subscribe_path": "/_aether/api/v1/subscribe",
      "default_route": default_route,
      "client_version": native_view_packages.client_version_for(
          config, "macos"
      ),
      "mode": route_mode(),
  }

  shutil.rmtree(
      os.path.join(dest_macos, "Sources", "Resources"), ignore_errors=True
  )
  for subpath in ["Resources", ""]:
    target_dir = os.path.join(dest_macos, subpath) if subpath else dest_macos
    if subpath:
      os.makedirs(target_dir, exist_ok=True)
    net_config_path = os.path.join(target_dir, "aether_network_config.json")
    with open(net_config_path, "w", encoding="utf-8") as f:
      json.dump(net_config, f, indent=2)


def _update_plist_string_key(content: str, key: str, value: str) -> str:
  """Updates or inserts a top-level `<key>...</key><string>...</string>` in a plist."""
  if f"<key>{key}</key>" in content:
    return re.sub(
        rf"<key>{re.escape(key)}</key>\s*<string>[^<]*</string>",
        f"<key>{key}</key>\n    <string>{value}</string>",
        content,
    )
  return content.replace(
      "<dict>",
      f"<dict>\n    <key>{key}</key>\n    <string>{value}</string>",
      1,
  )


def stage_ios_app_plist(dest_ios: str, config: dict, app_name: str):
  """Injects bundle name, display name, version, bundle_id, and build_number into Info.plist."""
  app_title = config.get("name", app_name)
  app_version = str(config.get("version") or "1.0").strip() or "1.0"
  ios_cfg = config.get("ios") if isinstance(config.get("ios"), dict) else {}
  bundle_id = str(
      ios_cfg.get("bundle_id") or config.get("bundle_id") or ""
  ).strip()
  raw_build_num = (
      ios_cfg.get("build_number")
      or config.get("build_number")
      or config.get("version_code")
  )
  build_number = str(raw_build_num).strip() if raw_build_num else ""
  plist_path = os.path.join(dest_ios, "Info.plist")
  if not os.path.exists(plist_path):
    return

  try:
    with open(plist_path, "r", encoding="utf-8") as f:
      content = f.read()

    content = _update_plist_string_key(content, "CFBundleName", app_title)
    content = _update_plist_string_key(
        content, "CFBundleDisplayName", app_title
    )
    if "<key>CFBundleShortVersionString</key>" in content:
      content = _update_plist_string_key(
          content, "CFBundleShortVersionString", app_version
      )
    if bundle_id:
      content = _update_plist_string_key(
          content, "CFBundleIdentifier", bundle_id
      )
    if build_number:
      content = _update_plist_string_key(
          content, "CFBundleVersion", build_number
      )

    with open(plist_path, "w", encoding="utf-8") as f:
      f.write(content)
  except Exception as e:
    print(f"⚠️ Warning: Failed to update Info.plist: {e}")


def stage_macos_app_plist(
    dest_macos: str, config: dict[str, Any], app_name: str
):
  """Injects CFBundleDisplayName, CFBundleName, and LSMinimumSystemVersion into Info.plist."""
  stage_ios_app_plist(dest_macos, config, app_name)
  macos_cfg = (
      config.get("macos") if isinstance(config.get("macos"), dict) else {}
  )
  bundle_id = str(
      macos_cfg.get("bundle_id") or config.get("bundle_id") or ""
  ).strip()
  raw_build_num = (
      macos_cfg.get("build_number")
      or config.get("build_number")
      or config.get("version_code")
  )
  build_number = str(raw_build_num).strip() if raw_build_num else ""
  plist_path = os.path.join(dest_macos, "Info.plist")
  if not os.path.exists(plist_path):
    return
  try:
    with open(plist_path, "r", encoding="utf-8") as f:
      content = f.read()
    if bundle_id:
      content = _update_plist_string_key(
          content, "CFBundleIdentifier", bundle_id
      )
    if build_number:
      content = _update_plist_string_key(
          content, "CFBundleVersion", build_number
      )
    if "<key>LSMinimumSystemVersion</key>" not in content:
      content = content.replace(
          "<dict>",
          "<dict>\n    <key>LSMinimumSystemVersion</key>\n"
          "    <string>13.0</string>",
          1,
      )
    with open(plist_path, "w", encoding="utf-8") as f:
      f.write(content)
  except OSError as e:
    print(f"⚠️ Warning: Failed to update macOS Info.plist: {e}")


# --- Open links (developer host only) ---------------------------------------
#
# A developer host such as AetherUX opens other developers' apps from links:
# `https://aetherux.dev/open#url=<dev server URL>&t=<server id>` (what the dev
# server's QR code can carry, see tools/dev_runner.py) and
# `aetherux://open?url=...&t=...`. Only a developer host claims them: every
# other Aether app is built from the same harness and must not.
OPEN_LINK_HOST = "aetherux.dev"
OPEN_LINK_PATH = "/open"
OPEN_LINK_SCHEME = "aetherux"
_OPEN_LINKS_BEGIN = "<!-- aether:open-links -->"
_OPEN_LINKS_END = "<!-- /aether:open-links -->"
_ANDROID_SINGLE_TASK = '\n            android:launchMode="singleTask"'
IOS_ENTITLEMENTS_FILE = "AetherApp.entitlements"

_MEDIA_PERMS_BEGIN = "<!-- aether:media-permissions -->"
_MEDIA_PERMS_END = "<!-- /aether:media-permissions -->"
_MEDIA_BEGIN = "<!-- aether:media -->"
_MEDIA_END = "<!-- /aether:media -->"
_ANDROID_SUPPORTS_PIP = '\n            android:supportsPictureInPicture="true"'
_GRADLE_CAST_BEGIN = "// aether:media-cast"
_GRADLE_CAST_END = "// /aether:media-cast"
DEFAULT_CAST_RECEIVER_APP_ID = "CC1AD845"

_NOTIFICATIONS_PERMS_BEGIN = "<!-- aether:notifications-permissions -->"
_NOTIFICATIONS_PERMS_END = "<!-- /aether:notifications-permissions -->"
_NOTIFICATIONS_BEGIN = "<!-- aether:notifications -->"
_NOTIFICATIONS_END = "<!-- /aether:notifications -->"
_GRADLE_PUSH_FCM_BEGIN = "// aether:notifications-fcm"
_GRADLE_PUSH_FCM_END = "// /aether:notifications-fcm"
DEFAULT_NOTIFICATION_CHANNEL_ID = "aether_default"

_APP_FUNCTIONS_BEGIN = "<!-- aether:app-functions -->"
_APP_FUNCTIONS_END = "<!-- /aether:app-functions -->"
_GRADLE_APP_FUNCTIONS_BEGIN = "// aether:app-functions"
_GRADLE_APP_FUNCTIONS_END = "// /aether:app-functions"
APP_FUNCTIONS_VERSION = "1.1.0-alpha01"


def _agent_tools_config(config: dict[str, Any]) -> dict[str, Any]:
  cfg = config.get("agent_tools")
  return cfg if isinstance(cfg, dict) else {}


def android_app_functions_enabled(config: dict[str, Any]) -> bool:
  """Whether `agent_tools.android_app_functions` opts the app into AppFunctions.

  Off by default: AppFunctions need compileSdk 36 and the KSP plugin
  (`com.google.devtools.ksp`), which the default Android harness does not use.

  Args:
    config: The app's `aether_app_config.json`.

  Returns:
    Whether to stage `AetherAppFunctions.kt` and its service.
  """
  return bool(_agent_tools_config(config).get("android_app_functions", False))


def stage_android_app_functions(
    dest_android: str, dist_dir: str, config: dict[str, Any]
) -> list[dict[str, Any]]:
  """Stages the screens' agent tools as AppFunctions (opt-in).

  Writes `AetherAppFunctions.kt` (one `@AppFunctionDeclaration` per tool of
  `dist/_aether/agent_tools.json`, forwarding to the SDK's `AgentTools`),
  a startup provider that keeps foreground tools enabled only while their
  screen shows, the `<service>` the AppFunctions compiler generates, and the
  Gradle dependencies. Every earlier staging is removed first, so a rebuild
  without tools (or without the opt-in) leaves none behind.

  Args:
    dest_android: The staged Android project.
    dist_dir: The app's compiled dist/ directory.
    config: The app's `aether_app_config.json`.

  Returns:
    The tools staged (empty when none or not opted in).
  """
  gen_dir = os.path.join(
      dest_android,
      "app",
      "src",
      "main",
      "java",
      *agent_tools_codegen.KOTLIN_PACKAGE.split("."),
  )
  gen_file = os.path.join(gen_dir, "AetherAppFunctions.kt")
  init_file = os.path.join(gen_dir, "AetherAppFunctionsInitializer.kt")
  for f in (gen_file, init_file):
    if os.path.exists(f):
      os.remove(f)
  manifest = os.path.join(
      dest_android, "app", "src", "main", "AndroidManifest.xml"
  )
  gradle_file = os.path.join(dest_android, "app", "native_views.gradle.kts")
  if os.path.isfile(manifest):
    with open(manifest, "r", encoding="utf-8") as f:
      content = _strip_block(f.read(), _APP_FUNCTIONS_BEGIN, _APP_FUNCTIONS_END)
    with open(manifest, "w", encoding="utf-8") as f:
      f.write(content)
  if os.path.isfile(gradle_file):
    with open(gradle_file, "r", encoding="utf-8") as f:
      gradle_text = _strip_block(
          f.read(), _GRADLE_APP_FUNCTIONS_BEGIN, _GRADLE_APP_FUNCTIONS_END
      )
    gradle_text = (gradle_text.rstrip() + "\n") if gradle_text.strip() else ""
    with open(gradle_file, "w", encoding="utf-8") as f:
      f.write(gradle_text)

  tools = agent_tools_codegen.read_agent_tools_manifest(dist_dir)
  if not tools or not android_app_functions_enabled(config):
    if tools:
      print(
          f"ℹ️  [Agent Tools] {len(tools)} tool(s) are available to in-app"
          " agents (AgentTools); set agent_tools.android_app_functions"
          " to expose them as AppFunctions."
      )
    return []

  os.makedirs(gen_dir, exist_ok=True)
  with open(gen_file, "w", encoding="utf-8") as f:
    f.write(agent_tools_codegen.kotlin_app_functions(tools))
  pkg = agent_tools_codegen.KOTLIN_PACKAGE
  with open(init_file, "w", encoding="utf-8") as f:
    f.write(
        "// Generated by tools/scaffolder.py. Do not edit.\npackage"
        f" {pkg}\n\nimport android.content.ContentProvider\nimport"
        " android.content.ContentValues\nimport"
        " android.database.Cursor\nimport android.net.Uri\n\n/** Installs"
        " [AetherAppFunctionAvailability] when the app starts. */\nclass"
        " AetherAppFunctionsInitializer : ContentProvider() {\n  override fun"
        " onCreate(): Boolean {\n    context?.let {"
        " AetherAppFunctionAvailability.install(it) }\n    return true\n "
        " }\n\n  override fun query(u: Uri, p: Array<String>?, s: String?, a:"
        " Array<String>?, o: String?): Cursor? = null\n\n  override fun"
        " getType(u: Uri): String? = null\n\n  override fun insert(u: Uri, v:"
        " ContentValues?): Uri? = null\n\n  override fun delete(u: Uri, s:"
        " String?, a: Array<String>?): Int = 0\n\n  override fun update(u:"
        " Uri, v: ContentValues?, s: String?, a: Array<String>?): Int ="
        " 0\n}\n"
    )
  if os.path.isfile(manifest):
    with open(manifest, "r", encoding="utf-8") as f:
      content = f.read()
    block = (
        f"        {_APP_FUNCTIONS_BEGIN}\n"
        "        <service\n"
        "           "
        f' android:name="{pkg}.{agent_tools_codegen.KOTLIN_SERVICE_NAME}"\n'
        '            android:exported="true"\n'
        "           "
        ' android:permission="android.permission.BIND_APP_FUNCTION_SERVICE">\n'
        "            <property\n"
        '                android:name="android.app.appfunctions.schema"\n'
        '                android:value="app_functions_schema.xsd" />\n'
        "            <property\n"
        '                android:name="android.app.appfunctions.v2"\n'
        "               "
        f' android:value="{agent_tools_codegen.KOTLIN_XML_FILE}.xml" />\n'
        "            <intent-filter>\n"
        "                <action"
        ' android:name="android.app.appfunctions.AppFunctionService" />\n'
        "            </intent-filter>\n"
        "        </service>\n"
        "        <provider\n"
        f'            android:name="{pkg}.AetherAppFunctionsInitializer"\n'
        "           "
        ' android:authorities="${applicationId}.aether-app-functions"\n'
        '            android:exported="false" />\n'
        f"        {_APP_FUNCTIONS_END}\n"
        "    </application>"
    )
    content = content.replace("    </application>", block, 1)
    with open(manifest, "w", encoding="utf-8") as f:
      f.write(content)
  if os.path.isfile(gradle_file):
    with open(gradle_file, "a", encoding="utf-8") as f:
      f.write(
          f"\n{_GRADLE_APP_FUNCTIONS_BEGIN}\n"
          "// Needs the KSP plugin (com.google.devtools.ksp) on the app"
          " module.\n"
          "dependencies {\n"
          '    implementation("androidx.appfunctions:appfunctions:'
          f'{APP_FUNCTIONS_VERSION}")\n'
          '    add("ksp", "androidx.appfunctions:appfunctions-compiler:'
          f'{APP_FUNCTIONS_VERSION}")\n'
          "}\n"
          f"{_GRADLE_APP_FUNCTIONS_END}\n"
      )
  print(
      f"✅ [Agent Tools] {len(tools)} tool(s) staged as AppFunctions"
      " (requires compileSdk 36 and the KSP plugin)."
  )
  return tools


IOS_APP_INTENTS_FILE = os.path.join(
    "Sources", "AgentTools", "AetherGeneratedAppIntents.swift"
)


def stage_ios_app_intents(dest_ios: str, dist_dir: str) -> list[dict[str, Any]]:
  """Stages the screens' agent tools as App Intents.

  Writes `Sources/AgentTools/AetherGeneratedAppIntents.swift` (one `AppIntent`
  per tool of `dist/_aether/agent_tools.json`, forwarding to the SDK's
  `Intents`, plus App Shortcuts for the tools that need no
  argument), which `stage_ios_xcodeproj` adds to the app target. App Intents
  are part of iOS 16, so unlike Android's AppFunctions this needs no opt-in.
  Removes an earlier staging first.

  Args:
    dest_ios: The staged iOS project.
    dist_dir: The app's compiled dist/ directory.

  Returns:
    The tools staged.
  """
  path = os.path.join(dest_ios, IOS_APP_INTENTS_FILE)
  if os.path.exists(path):
    os.remove(path)
  tools = agent_tools_codegen.read_agent_tools_manifest(dist_dir)
  if not tools:
    return []
  os.makedirs(os.path.dirname(path), exist_ok=True)
  with open(path, "w", encoding="utf-8") as f:
    f.write(agent_tools_codegen.swift_app_intents(tools))
  print(f"✅ [Agent Tools] {len(tools)} tool(s) staged as App Intents.")
  return tools


def is_dev_host(config: dict) -> bool:
  """Whether `aether_app_config.json` declares a developer host."""
  return config.get("app_kind") == "dev_host"


def _strip_open_links(content: str) -> str:
  """Removes a previously staged open-links block (idempotent restaging)."""
  return re.sub(
      r"\n?[ \t]*"
      + re.escape(_OPEN_LINKS_BEGIN)
      + r".*?"
      + re.escape(_OPEN_LINKS_END),
      "",
      content,
      flags=re.DOTALL,
  )


def android_open_link_filters() -> str:
  """The intent filters a developer host's MainActivity claims open links with.

  The https filter auto-verifies against
  https://aetherux.dev/.well-known/assetlinks.json;
  until that file is served, Android opens those links in the browser instead.
  """
  return f"""
            {_OPEN_LINKS_BEGIN}
            <intent-filter android:autoVerify="true">
                <action android:name="android.intent.action.VIEW" />
                <category android:name="android.intent.category.DEFAULT" />
                <category android:name="android.intent.category.BROWSABLE" />
                <data android:scheme="https" />
                <data android:host="{OPEN_LINK_HOST}" />
                <data android:path="{OPEN_LINK_PATH}" />
            </intent-filter>
            <intent-filter>
                <action android:name="android.intent.action.VIEW" />
                <category android:name="android.intent.category.DEFAULT" />
                <category android:name="android.intent.category.BROWSABLE" />
                <data android:scheme="{OPEN_LINK_SCHEME}" android:host="open" />
            </intent-filter>
            {_OPEN_LINKS_END}"""


def stage_android_open_links(dest_android: str, config: dict) -> None:
  """Adds (developer host) or removes (any other app) the open-link intent filters.

  A developer host's activity is also `singleTask`, so a link that arrives while
  it runs reaches
  the running host (`onNewIntent`) instead of starting a second one.
  """
  manifest = os.path.join(
      dest_android, "app", "src", "main", "AndroidManifest.xml"
  )
  if not os.path.exists(manifest):
    return
  with open(manifest, "r", encoding="utf-8") as f:
    content = f.read()
  content = _strip_open_links(content).replace(_ANDROID_SINGLE_TASK, "")
  if is_dev_host(config):
    activity = 'android:name=".MainActivity"'
    content = content.replace(activity, activity + _ANDROID_SINGLE_TASK, 1)
    launcher_end = content.find("</intent-filter>")
    if launcher_end < 0:
      print(
          "  ⚠️  No intent filter in the Android manifest; open links not"
          " claimed"
      )
    else:
      cut = launcher_end + len("</intent-filter>")
      content = content[:cut] + android_open_link_filters() + content[cut:]
  with open(manifest, "w", encoding="utf-8") as f:
    f.write(content)
  if is_dev_host(config):
    print(
        f"  ✓ Claimed open links (https://{OPEN_LINK_HOST}{OPEN_LINK_PATH},"
        f" {OPEN_LINK_SCHEME}://open)"
    )


def ios_open_link_plist_entries() -> str:
  """The `CFBundleURLTypes` entry that claims the `aetherux://` scheme."""
  return f"""
    {_OPEN_LINKS_BEGIN}
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key>
            <string>dev.aetherux.open</string>
            <key>CFBundleURLSchemes</key>
            <array>
                <string>{OPEN_LINK_SCHEME}</string>
            </array>
        </dict>
    </array>
    {_OPEN_LINKS_END}"""


def ios_open_link_entitlements() -> str:
  """Associated Domains for Universal Links on https://aetherux.dev.

  Apple fetches https://aetherux.dev/.well-known/apple-app-site-association when
  the app is
  installed; until it is served, those links open in Safari instead.
  """
  return f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>com.apple.developer.associated-domains</key>
    <array>
        <string>applinks:{OPEN_LINK_HOST}</string>
    </array>
</dict>
</plist>
"""


def stage_ios_open_links(
    dest_ios: str, config: dict, app_name: str = ""
) -> None:
  """Adds (developer host) or removes (any other app) the iOS open-link claims.

  The URL scheme goes in Info.plist. Universal Links need the Associated Domains
  entitlement, staged as `<ProductName>.entitlements` for the app target's
  `CODE_SIGN_ENTITLEMENTS` (the provisioning profile must carry the capability
  too).
  """
  plist = os.path.join(dest_ios, "Info.plist")
  entitlements_name = ios_entitlements_file(config, app_name)
  entitlements = os.path.join(dest_ios, entitlements_name)
  legacy_entitlements = os.path.join(dest_ios, IOS_ENTITLEMENTS_FILE)
  if os.path.exists(plist):
    with open(plist, "r", encoding="utf-8") as f:
      content = _strip_open_links(f.read())
    if is_dev_host(config):
      content = content.replace(
          "<dict>", "<dict>" + ios_open_link_plist_entries(), 1
      )
    with open(plist, "w", encoding="utf-8") as f:
      f.write(content)
  if is_dev_host(config):
    with open(entitlements, "w", encoding="utf-8") as f:
      f.write(ios_open_link_entitlements())
    if (
        entitlements_name != IOS_ENTITLEMENTS_FILE
        and os.path.exists(legacy_entitlements)
    ):
      os.remove(legacy_entitlements)
    print(
        f"  ✓ Claimed open links ({OPEN_LINK_SCHEME}://open;"
        f" applinks:{OPEN_LINK_HOST} in {entitlements_name})"
    )
  else:
    if os.path.exists(entitlements):
      os.remove(entitlements)
    if os.path.exists(legacy_entitlements):
      os.remove(legacy_entitlements)


def _strip_block(content: str, begin: str, end: str) -> str:
  """Removes a previously staged delimited block (idempotent restaging)."""
  return re.sub(
      r"\n?[ \t]*" + re.escape(begin) + r".*?" + re.escape(end),
      "",
      content,
      flags=re.DOTALL,
  )


def _bundle_uses_remote_playback(
    abs_app_dir: str, out_app_dir: str = ""
) -> bool:
  """Reads `app_policy.media.remote_playback_used` from the compiled bundle."""
  dist_dir = resolve_mobile_dist_dir(abs_app_dir, out_app_dir)
  web_bundle = os.path.join(
      dist_dir, "_aether", "bundles", "bundle.web.latest.json"
  )
  if os.path.isfile(web_bundle):
    try:
      with open(web_bundle, "r", encoding="utf-8") as f:
        data = json.load(f)
      media = (data.get("app_policy") or {}).get("media") or {}
      return bool(media.get("remote_playback_used", False))
    except Exception:
      return False
  return False


def stage_android_media(
    dest_android: str, config: dict, remote_playback_used: bool | None = None
) -> None:
  """Stages Android media permissions, service, PiP flag, and opt-in Cast module (§A.6 & §A.8)."""
  manifest = os.path.join(
      dest_android, "app", "src", "main", "AndroidManifest.xml"
  )
  cast_dir = os.path.join(
      dest_android,
      "app",
      "src",
      "main",
      "java",
      "com",
      "google",
      "aetherux",
      "cast",
  )
  if os.path.exists(cast_dir):
    shutil.rmtree(cast_dir)

  gradle_file = os.path.join(dest_android, "app", "native_views.gradle.kts")
  if os.path.isfile(gradle_file):
    with open(gradle_file, "r", encoding="utf-8") as f:
      gradle_text = _strip_block(f.read(), _GRADLE_CAST_BEGIN, _GRADLE_CAST_END)
    gradle_text = (gradle_text.rstrip() + "\n") if gradle_text.strip() else ""
    with open(gradle_file, "w", encoding="utf-8") as f:
      f.write(gradle_text)

  if not os.path.exists(manifest):
    return
  with open(manifest, "r", encoding="utf-8") as f:
    content = f.read()
  content = _strip_block(content, _MEDIA_PERMS_BEGIN, _MEDIA_PERMS_END)
  content = _strip_block(content, _MEDIA_BEGIN, _MEDIA_END)
  content = content.replace(_ANDROID_SUPPORTS_PIP, "")

  media = config.get("media")
  if is_dev_host(config) or not isinstance(media, dict):
    with open(manifest, "w", encoding="utf-8") as f:
      f.write(content)
    return

  bg_audio = bool(media.get("background_audio", False))
  pip = bool(media.get("pip", False))
  routes = media.get("remote_playback") or []
  has_cast = isinstance(routes, list) and "cast" in routes
  used = (
      bool(media.get("remote_playback_used", False))
      if remote_playback_used is None
      else bool(remote_playback_used)
  )
  stage_cast = has_cast and used
  receiver_id = (
      str(media.get("cast_receiver_app_id") or "").strip()
      or DEFAULT_CAST_RECEIVER_APP_ID
  )

  if bg_audio:
    post_notif_line = ""
    if "android.permission.POST_NOTIFICATIONS" not in content:
      post_notif_line = (
          "\n    <uses-permission"
          ' android:name="android.permission.POST_NOTIFICATIONS" />'
      )
    perms_block = f"""
    {_MEDIA_PERMS_BEGIN}
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE" />
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK" />{post_notif_line}
    {_MEDIA_PERMS_END}"""
    net_perm = (
        "<uses-permission"
        ' android:name="android.permission.ACCESS_NETWORK_STATE" />'
    )
    if net_perm in content:
      content = content.replace(net_perm, net_perm + perms_block, 1)
    else:
      app_tag = "<application"
      idx = content.find(app_tag)
      if idx >= 0:
        content = (
            content[:idx]
            + perms_block.lstrip("\n")
            + "\n\n    "
            + content[idx:]
        )

  if pip:
    activity = 'android:name=".MainActivity"'
    content = content.replace(activity, activity + _ANDROID_SUPPORTS_PIP, 1)

  if bg_audio or stage_cast:
    app_entries = [f"        {_MEDIA_BEGIN}"]
    if bg_audio:
      app_entries.append(
          "        <service\n           "
          ' android:name="com.google.aetherux.render.MediaPlaybackService"\n'
          '            android:enabled="true"\n           '
          ' android:exported="false"\n           '
          ' android:foregroundServiceType="mediaPlayback" />'
      )
    if stage_cast:
      app_entries.append(
          "        <meta-data\n"
          "           "
          ' android:name="com.google.android.gms.cast.framework.OPTIONS_PROVIDER_CLASS_NAME"\n'
          "           "
          ' android:value="com.google.aetherux.cast.CastOptionsProvider"'
          " />\n"
          "        <meta-data\n"
          "           "
          ' android:name="com.google.aetherux.cast.RECEIVER_APP_ID"\n'
          f'            android:value="{receiver_id}" />'
      )
    app_entries.append(f"        {_MEDIA_END}")
    block = "\n".join(app_entries) + "\n    </application>"
    content = content.replace("    </application>", block, 1)

  with open(manifest, "w", encoding="utf-8") as f:
    f.write(content)

  if stage_cast:
    project_root = find_project_root()
    cast_src = os.path.join(
        project_root,
        "client",
        "android",
        "compose",
        "cast",
        "src",
        "com",
        "google",
        "aetherux",
        "cast",
        "MediaCast.kt",
    )
    if os.path.isfile(cast_src):
      os.makedirs(cast_dir, exist_ok=True)
      shutil.copyfile(cast_src, os.path.join(cast_dir, "MediaCast.kt"))
    if os.path.isfile(gradle_file):
      with open(gradle_file, "a", encoding="utf-8") as f:
        f.write(
            f"\n{_GRADLE_CAST_BEGIN}\n"
            "dependencies {\n"
            '    implementation("com.google.android.gms:play-services-cast-framework:21.5.0")\n'
            '    implementation("androidx.mediarouter:mediarouter:1.7.0")\n'
            "}\n"
            f"{_GRADLE_CAST_END}\n"
        )


_GRADLE_VIEWFINDER_BEGIN = "// aether:viewfinder"
_GRADLE_VIEWFINDER_END = "// /aether:viewfinder"
_VIEWFINDER_MANIFEST_BEGIN = "<!-- aether:viewfinder -->"
_VIEWFINDER_MANIFEST_END = "<!-- /aether:viewfinder -->"
_VIEWFINDER_TRIGGER = b"onBarcodeScanned"
# ML Kit's barcode decoder: unbundled (about 200 KB; the model comes from Play
# services) unless `android.scanner.bundled_decoder` asks for the bundled one
# (about 2.4 MB per ABI; works without Play services).
_MLKIT_UNBUNDLED = "com.google.android.gms:play-services-mlkit-barcode-scanning:18.3.1"
_MLKIT_BUNDLED = "com.google.mlkit:barcode-scanning:17.3.0"
_CAMERAX_VERSION = "1.3.4"


def _bundle_reads_barcodes(mobile_dist: str) -> bool:
  """Whether a compiled screen in `mobile_dist` has an `onBarcodeScanned` handler."""
  if not mobile_dist or not os.path.isdir(mobile_dist):
    return False
  for root, _, files in os.walk(mobile_dist):
    for name in files:
      if not name.endswith(".pb"):
        continue
      try:
        with open(os.path.join(root, name), "rb") as f:
          if _VIEWFINDER_TRIGGER in f.read():
            return True
      except OSError:
        continue
  return False


def stage_android_viewfinder(
    dest_android: str, config: dict, mobile_dist: str = ""
) -> bool:
  """Stages the optional viewfinder module (CameraX + ML Kit) when the app needs it.

  It is staged when a screen reads barcodes from a `CAMERA_VIEW`
  (`onBarcodeScanned`), or when `android.scanner.viewfinder` is `true`;
  `android.scanner.viewfinder: false` never stages it. One-shot scans use
  Google's code scanner, which is in every app and adds almost nothing.

  Args:
    dest_android: The staged Android project.
    config: The app's `aether_app_config.json`.
    mobile_dist: The compiled mobile bundle, scanned for `onBarcodeScanned`.

  Returns:
    Whether the module was staged.
  """
  module_dir = os.path.join(
      dest_android,
      "app",
      "src",
      "main",
      "java",
      "com",
      "google",
      "aetherux",
      "viewfinder",
  )
  if os.path.exists(module_dir):
    shutil.rmtree(module_dir)
  gradle_file = os.path.join(dest_android, "app", "native_views.gradle.kts")
  if os.path.isfile(gradle_file):
    with open(gradle_file, "r", encoding="utf-8") as f:
      gradle_text = _strip_block(
          f.read(), _GRADLE_VIEWFINDER_BEGIN, _GRADLE_VIEWFINDER_END
      )
    gradle_text = (gradle_text.rstrip() + "\n") if gradle_text.strip() else ""
    with open(gradle_file, "w", encoding="utf-8") as f:
      f.write(gradle_text)
  manifest = os.path.join(
      dest_android, "app", "src", "main", "AndroidManifest.xml"
  )
  manifest_text = ""
  if os.path.isfile(manifest):
    with open(manifest, "r", encoding="utf-8") as f:
      manifest_text = _strip_block(
          f.read(), _VIEWFINDER_MANIFEST_BEGIN, _VIEWFINDER_MANIFEST_END
      )

  android_cfg = config.get("android")
  scanner = android_cfg.get("scanner") if isinstance(android_cfg, dict) else None
  scanner = scanner if isinstance(scanner, dict) else {}
  requested = scanner.get("viewfinder")
  stage = (
      bool(requested)
      if isinstance(requested, bool)
      else _bundle_reads_barcodes(mobile_dist)
  )
  bundled = bool(scanner.get("bundled_decoder", False))

  if stage and manifest_text:
    block = (
        f"    {_VIEWFINDER_MANIFEST_BEGIN}\n"
        '    <uses-permission android:name="android.permission.CAMERA" />\n'
        '    <uses-feature android:name="android.hardware.camera.any"'
        ' android:required="false" />\n'
        f"    {_VIEWFINDER_MANIFEST_END}\n"
    )
    if not bundled:
      # Download the unbundled model at install rather than on first scan.
      meta = (
          f"        {_VIEWFINDER_MANIFEST_BEGIN}\n"
          "        <meta-data\n"
          '            android:name="com.google.mlkit.vision.DEPENDENCIES"\n'
          '            android:value="barcode" />\n'
          f"        {_VIEWFINDER_MANIFEST_END}\n"
          "    </application>"
      )
      manifest_text = manifest_text.replace("    </application>", meta, 1)
    idx = manifest_text.find("    <application")
    if idx >= 0:
      manifest_text = manifest_text[:idx] + block + manifest_text[idx:]
  if os.path.isfile(manifest):
    with open(manifest, "w", encoding="utf-8") as f:
      f.write(manifest_text)
  if not stage:
    return False

  project_root = find_project_root()
  src = os.path.join(
      project_root,
      "client",
      "android",
      "compose",
      "viewfinder",
      "src",
      "com",
      "google",
      "aetherux",
      "viewfinder",
      "AetherViewfinderModule.kt",
  )
  if os.path.isfile(src):
    os.makedirs(module_dir, exist_ok=True)
    shutil.copyfile(src, os.path.join(module_dir, "AetherViewfinderModule.kt"))
  with open(gradle_file, "a", encoding="utf-8") as f:
    f.write(
        f"\n{_GRADLE_VIEWFINDER_BEGIN}\n"
        "dependencies {\n"
        f'    implementation("{_MLKIT_BUNDLED if bundled else _MLKIT_UNBUNDLED}")\n'
        f'    implementation("androidx.camera:camera-camera2:{_CAMERAX_VERSION}")\n'
        f'    implementation("androidx.camera:camera-lifecycle:{_CAMERAX_VERSION}")\n'
        f'    implementation("androidx.camera:camera-view:{_CAMERAX_VERSION}")\n'
        "}\n"
        f"{_GRADLE_VIEWFINDER_END}\n"
    )
  print(
      "  ✓ Staged the Android viewfinder module"
      f" ({'bundled' if bundled else 'unbundled'} ML Kit decoder)"
  )
  return True


def stage_ios_media(
    dest_ios: str, config: dict, remote_playback_used: bool | None = None
) -> None:
  """Stages iOS background audio mode, Cast Info.plist strings, and opt-in Cast module (§A.6 & §A.8)."""
  plist = os.path.join(dest_ios, "Info.plist")
  cast_dir = os.path.join(dest_ios, "Sources", "Cast")
  if os.path.exists(cast_dir):
    shutil.rmtree(cast_dir)

  if not os.path.exists(plist):
    return
  with open(plist, "r", encoding="utf-8") as f:
    content = _strip_block(f.read(), _MEDIA_BEGIN, _MEDIA_END)

  media = config.get("media")
  if is_dev_host(config) or not isinstance(media, dict):
    with open(plist, "w", encoding="utf-8") as f:
      f.write(content)
    return

  bg_audio = bool(media.get("background_audio", False))
  routes = media.get("remote_playback") or []
  has_cast = isinstance(routes, list) and "cast" in routes
  used = (
      bool(media.get("remote_playback_used", False))
      if remote_playback_used is None
      else bool(remote_playback_used)
  )
  stage_cast = has_cast and used
  receiver_id = (
      str(media.get("cast_receiver_app_id") or "").strip()
      or DEFAULT_CAST_RECEIVER_APP_ID
  )

  if bg_audio or stage_cast:
    lines = ["", f"    {_MEDIA_BEGIN}"]
    if bg_audio:
      lines.extend([
          "    <key>UIBackgroundModes</key>",
          "    <array>",
          "        <string>audio</string>",
          "    </array>",
      ])
    if stage_cast:
      lines.extend([
          "    <key>NSLocalNetworkUsageDescription</key>",
          (
              "    <string>Discover and connect to Google Cast devices on your"
              " local network.</string>"
          ),
          "    <key>NSBluetoothAlwaysUsageDescription</key>",
          "    <string>Discover nearby Google Cast devices.</string>",
          "    <key>NSBonjourServices</key>",
          "    <array>",
          "        <string>_googlecast._tcp</string>",
          f"        <string>_{receiver_id}._googlecast._tcp</string>",
          "    </array>",
      ])
    lines.append(f"    {_MEDIA_END}")
    content = content.replace("<dict>", "<dict>" + "\n".join(lines), 1)

  with open(plist, "w", encoding="utf-8") as f:
    f.write(content)

  if stage_cast:
    project_root = find_project_root()
    cast_src = os.path.join(
        project_root,
        "client",
        "ios",
        "swiftui",
        "cast",
        "MediaCast.swift",
    )
    if os.path.isfile(cast_src):
      os.makedirs(cast_dir, exist_ok=True)
      shutil.copyfile(cast_src, os.path.join(cast_dir, "MediaCast.swift"))


def _notifications_enabled(config: dict[str, object]) -> bool:
  """Whether `notifications` is enabled in `aether_app_config.json` (never on a dev_host)."""
  if is_dev_host(config):
    return False
  notif = config.get("notifications")
  if isinstance(notif, bool):
    return notif
  if isinstance(notif, dict):
    return bool(notif.get("enabled", True))
  return False


def stage_android_notifications(
    dest_android: str, config: dict[str, object]
) -> None:
  """Stages Android push notification permissions, default channel metadata, and opt-in FCM module (§C.3 & §C.6)."""
  manifest = os.path.join(
      dest_android, "app", "src", "main", "AndroidManifest.xml"
  )
  fcm_dir = os.path.join(
      dest_android,
      "app",
      "src",
      "main",
      "java",
      "com",
      "google",
      "aetherux",
      "push",
      "fcm",
  )
  if os.path.exists(fcm_dir):
    shutil.rmtree(fcm_dir)

  gradle_file = os.path.join(dest_android, "app", "native_views.gradle.kts")
  if os.path.isfile(gradle_file):
    with open(gradle_file, "r", encoding="utf-8") as f:
      gradle_text = _strip_block(
          f.read(), _GRADLE_PUSH_FCM_BEGIN, _GRADLE_PUSH_FCM_END
      )
    gradle_text = (gradle_text.rstrip() + "\n") if gradle_text.strip() else ""
    with open(gradle_file, "w", encoding="utf-8") as f:
      f.write(gradle_text)

  if not os.path.exists(manifest):
    return
  with open(manifest, "r", encoding="utf-8") as f:
    content = f.read()
  content = _strip_block(
      content, _NOTIFICATIONS_PERMS_BEGIN, _NOTIFICATIONS_PERMS_END
  )
  content = _strip_block(content, _NOTIFICATIONS_BEGIN, _NOTIFICATIONS_END)

  if not _notifications_enabled(config):
    with open(manifest, "w", encoding="utf-8") as f:
      f.write(content)
    return

  notif = config.get("notifications")
  android_cfg = (
      notif.get("android") if isinstance(notif, dict) else None
  ) or {}
  if not isinstance(android_cfg, dict):
    android_cfg = {}
  transport = (
      str(android_cfg.get("transport") or "fcm").strip().lower() or "fcm"
  )
  channels = android_cfg.get("channels")
  first_channel_id = ""
  if isinstance(channels, list) and channels:
    first = channels[0]
    if isinstance(first, dict):
      first_channel_id = str(first.get("id") or "").strip()
  default_channel_id = (
      str(android_cfg.get("default_channel") or "").strip()
      or first_channel_id
      or DEFAULT_NOTIFICATION_CHANNEL_ID
  )

  if "android.permission.POST_NOTIFICATIONS" not in content:
    perms_block = f"""
    {_NOTIFICATIONS_PERMS_BEGIN}
    <uses-permission android:name="android.permission.POST_NOTIFICATIONS" />
    {_NOTIFICATIONS_PERMS_END}"""
    net_perm = (
        "<uses-permission"
        ' android:name="android.permission.ACCESS_NETWORK_STATE" />'
    )
    if net_perm in content:
      content = content.replace(net_perm, net_perm + perms_block, 1)
    else:
      app_tag = "<application"
      idx = content.find(app_tag)
      if idx >= 0:
        content = (
            content[:idx]
            + perms_block.lstrip("\n")
            + "\n\n    "
            + content[idx:]
        )

  app_entries = [
      f"        {_NOTIFICATIONS_BEGIN}",
      (
          "        <meta-data\n"
          "           "
          ' android:name="com.google.aetherux.notifications.DEFAULT_CHANNEL_ID"\n'
          f'            android:value="{default_channel_id}" />'
      ),
  ]
  if transport == "fcm":
    app_entries.append(
        "        <meta-data\n"
        "           "
        ' android:name="com.google.firebase.messaging.default_notification_channel_id"\n'
        f'            android:value="{default_channel_id}" />\n'
        "        <service\n"
        "           "
        ' android:name="com.google.aetherux.push.fcm.FcmMessagingService"\n'
        '            android:exported="false">\n'
        "            <intent-filter>\n"
        "                <action"
        ' android:name="com.google.firebase.MESSAGING_EVENT" />\n'
        "            </intent-filter>\n"
        "        </service>"
    )
  app_entries.append(f"        {_NOTIFICATIONS_END}")
  block = "\n".join(app_entries) + "\n    </application>"
  content = content.replace("    </application>", block, 1)

  with open(manifest, "w", encoding="utf-8") as f:
    f.write(content)

  if transport == "fcm":
    project_root = find_project_root()
    fcm_src = os.path.join(
        project_root,
        "client",
        "android",
        "compose",
        "push_fcm",
        "src",
        "com",
        "google",
        "aetherux",
        "push",
        "fcm",
        "PushFcm.kt",
    )
    if os.path.isfile(fcm_src):
      os.makedirs(fcm_dir, exist_ok=True)
      shutil.copyfile(fcm_src, os.path.join(fcm_dir, "PushFcm.kt"))
    if os.path.isfile(gradle_file):
      with open(gradle_file, "a", encoding="utf-8") as f:
        f.write(
            f"\n{_GRADLE_PUSH_FCM_BEGIN}\n"
            "dependencies {\n"
            '    implementation("com.google.firebase:firebase-messaging:24.0.0")\n'
            "}\n"
            f"{_GRADLE_PUSH_FCM_END}\n"
        )


def ios_push_entitlements(aps_env: str = "development") -> str:
  """The `aps-environment` entitlement for Apple Push Notification service (APNs)."""
  return f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>aps-environment</key>
    <string>{aps_env}</string>
</dict>
</plist>
"""


def stage_ios_notifications(
    dest_ios: str, config: dict[str, object], app_name: str = ""
) -> None:
  """Stages iOS `aps-environment` push entitlement when `notifications` is enabled (§C.4 & §C.6)."""
  if is_dev_host(config):
    return
  entitlements_name = ios_entitlements_file(config, app_name)
  entitlements = os.path.join(dest_ios, entitlements_name)
  legacy_entitlements = os.path.join(dest_ios, IOS_ENTITLEMENTS_FILE)
  if _notifications_enabled(config):
    os.makedirs(dest_ios, exist_ok=True)
    aps_env = os.environ.get("AETHER_IOS_APS_ENV", "").strip().lower() or (
        "development" if route_mode() == "dev" else "production"
    )
    with open(entitlements, "w", encoding="utf-8") as f:
      f.write(ios_push_entitlements(aps_env))
    if (
        entitlements_name != IOS_ENTITLEMENTS_FILE
        and os.path.exists(legacy_entitlements)
    ):
      os.remove(legacy_entitlements)
  else:
    if os.path.exists(entitlements):
      os.remove(entitlements)
    if os.path.exists(legacy_entitlements):
      os.remove(legacy_entitlements)


def stage_ios_mobile_assets(abs_app_dir: str, dest_ios: str, dist_dir: str = ""):
  """Copies pre-compiled protobuf bundles, tokens, styles, and routes into ios/Resources/."""
  dist_dir = dist_dir or resolve_mobile_dist_dir(abs_app_dir)
  resources_dir = os.path.join(dest_ios, "Resources")
  os.makedirs(resources_dir, exist_ok=True)

  if os.path.exists(dist_dir):
    # Copy _aether bundles, styles, manifests if present
    dist_aether = os.path.join(dist_dir, "_aether")
    if os.path.exists(dist_aether):
      dest_aether = os.path.join(resources_dir, "_aether")
      if os.path.exists(dest_aether):
        try:
          shutil.rmtree(dest_aether)
        except Exception:
          pass
      for root, _, files in os.walk(dist_aether):
        rel_path = os.path.relpath(root, dist_aether)
        target_dir = os.path.join(dest_aether, rel_path) if rel_path != "." else dest_aether
        for f in files:
          if (
              f.endswith(_PRECOMPRESSED_SUFFIXES)
              or ".android." in f
              or ".macos." in f
              or ".web." in f
              or ".global." in f
              or ".flutter." in f
              or f.endswith((".js", ".css"))
          ):
            continue
          os.makedirs(target_dir, exist_ok=True)
          src_file = os.path.join(root, f)
          dest_file = os.path.join(target_dir, f)
          try:
            _copy_writable(src_file, dest_file)
          except Exception:
            pass

    # Copy static images and route .pb layouts from dist/ into Resources/
    _purge_precompressed_files(os.path.join(resources_dir, "images"))
    for root, dirs, files in os.walk(dist_dir):
      dirs[:] = [d for d in dirs if d != "_aether"]
      rel_path = os.path.relpath(root, dist_dir)
      for f in files:
        if f.endswith(_PRECOMPRESSED_SUFFIXES):
          continue
        is_route_pb = f.endswith(".pb")
        is_image_asset = rel_path == "images" or rel_path.startswith(
            "images" + os.sep
        )
        if not (is_route_pb or is_image_asset):
          continue
        target_dir = (
            os.path.join(resources_dir, rel_path)
            if rel_path != "."
            else resources_dir
        )
        os.makedirs(target_dir, exist_ok=True)
        try:
          _copy_writable(os.path.join(root, f), os.path.join(target_dir, f))
        except Exception:
          pass

    # If iOS-specific bundle exists, stage it into _aether/bundles/latest.pb,
    # Resources/latest.pb, Resources/main.pb, and dest_ios/main.pb
    ios_bundle_candidates = [
        os.path.join(dist_dir, "_aether", "bundles", "bundle.ios.latest.pb"),
        os.path.join(dist_dir, "_aether", "bundles", "latest_ios.pb"),
        os.path.join(dist_dir, "_aether", "bundles", "latest.pb"),
    ]
    ios_bundle = next(
        (p for p in ios_bundle_candidates if os.path.exists(p)), ""
    )
    if ios_bundle:
      dest_bundles = os.path.join(resources_dir, "_aether", "bundles")
      os.makedirs(dest_bundles, exist_ok=True)
      try:
        _copy_writable(
            ios_bundle, os.path.join(dest_bundles, "bundle.ios.latest.pb")
        )
        _copy_writable(ios_bundle, os.path.join(dest_bundles, "latest.pb"))
        _copy_writable(ios_bundle, os.path.join(resources_dir, "latest.pb"))
        _copy_writable(ios_bundle, os.path.join(resources_dir, "main.pb"))
        _copy_writable(ios_bundle, os.path.join(dest_ios, "main.pb"))
      except Exception:
        pass
    else:
      # Copy root index.pb, main.pb, or latest.pb
      for pb_name in ["main.pb", "index.pb", "latest_eager.pb", "latest.pb"]:
        cand_pb = os.path.join(dist_dir, pb_name)
        if os.path.exists(cand_pb):
          try:
            _copy_writable(cand_pb, os.path.join(resources_dir, pb_name))
            _copy_writable(cand_pb, os.path.join(dest_ios, pb_name))
            if not os.path.exists(os.path.join(resources_dir, "main.pb")):
              _copy_writable(cand_pb, os.path.join(resources_dir, "main.pb"))
              _copy_writable(cand_pb, os.path.join(dest_ios, "main.pb"))
          except Exception:
            pass

    # Install-time native asset seed (typed StyleSheet + iOS DesignTokens),
    # loaded from Bundle.main at SDK init.
    ios_seed = os.path.join(dist_dir, "_aether", "bundles", "aether_seed.ios.pb")
    if os.path.exists(ios_seed):
      _copy_writable(ios_seed, os.path.join(resources_dir, "aether_seed.pb"))
      aether_seed_dir = os.path.join(resources_dir, "aether")
      os.makedirs(aether_seed_dir, exist_ok=True)
      _copy_writable(ios_seed, os.path.join(aether_seed_dir, "seed.pb"))

    icons_pb = os.path.join(dist_dir, "_aether", "bundles", "aether_icons.pb")
    if os.path.exists(icons_pb):
      _copy_writable(icons_pb, os.path.join(resources_dir, "AetherIcons.pb"))

    dest_appicon = os.path.join(
        dest_ios, "Assets.xcassets", "AppIcon.appiconset"
    )
    _purge_precompressed_files(dest_appicon)
    dist_appicon = os.path.join(
        dist_dir, "ios", "Assets.xcassets", "AppIcon.appiconset"
    )
    if os.path.isdir(dist_appicon):
      os.makedirs(dest_appicon, exist_ok=True)
      for fname in os.listdir(dist_appicon):
        if fname.endswith(_PRECOMPRESSED_SUFFIXES):
          continue
        src_icon_f = os.path.join(dist_appicon, fname)
        if os.path.isfile(src_icon_f):
          _copy_writable(src_icon_f, os.path.join(dest_appicon, fname))

  # Scripting uses the Boa engine, which is compiled into the core Rust
  # crate behind the `boa_scripting` cargo feature. There is no separate
  # engine asset to stage: lean builds simply omit the feature.


def stage_macos_mobile_assets(
    abs_app_dir: str, dest_macos: str, dist_dir: str = ""
):
  """Copies pre-compiled protobuf bundles, tokens, styles, and routes into macos/Resources/."""
  dist_dir = dist_dir or resolve_mobile_dist_dir(abs_app_dir)
  resources_dir = os.path.join(dest_macos, "Resources")
  os.makedirs(resources_dir, exist_ok=True)

  if os.path.exists(dist_dir):
    dist_aether = os.path.join(dist_dir, "_aether")
    if os.path.exists(dist_aether):
      dest_aether = os.path.join(resources_dir, "_aether")
      if os.path.exists(dest_aether):
        try:
          shutil.rmtree(dest_aether)
        except OSError:
          pass
      for root, _, files in os.walk(dist_aether):
        rel_path = os.path.relpath(root, dist_aether)
        target_dir = (
            os.path.join(dest_aether, rel_path)
            if rel_path != "."
            else dest_aether
        )
        for f in files:
          if (
              f.endswith(_PRECOMPRESSED_SUFFIXES)
              or ".android." in f
              or ".ios." in f
              or ".web." in f
              or ".global." in f
              or ".flutter." in f
              or f.endswith((".js", ".css"))
          ):
            continue
          os.makedirs(target_dir, exist_ok=True)
          src_file = os.path.join(root, f)
          dest_file = os.path.join(target_dir, f)
          try:
            shutil.copyfile(src_file, dest_file)
          except OSError:
            pass

    _purge_precompressed_files(os.path.join(resources_dir, "images"))
    for root, dirs, files in os.walk(dist_dir):
      dirs[:] = [d for d in dirs if d != "_aether"]
      rel_path = os.path.relpath(root, dist_dir)
      for f in files:
        if f.endswith(_PRECOMPRESSED_SUFFIXES):
          continue
        is_route_pb = f.endswith(".pb")
        is_image_asset = rel_path == "images" or rel_path.startswith(
            "images" + os.sep
        )
        if not (is_route_pb or is_image_asset):
          continue
        target_dir = (
            os.path.join(resources_dir, rel_path)
            if rel_path != "."
            else resources_dir
        )
        os.makedirs(target_dir, exist_ok=True)
        try:
          shutil.copyfile(os.path.join(root, f), os.path.join(target_dir, f))
        except OSError:
          pass

    macos_bundle_candidates = [
        os.path.join(dist_dir, "_aether", "bundles", "bundle.macos.latest.pb"),
        os.path.join(dist_dir, "_aether", "bundles", "latest_macos.pb"),
        os.path.join(dist_dir, "_aether", "bundles", "latest.pb"),
    ]
    macos_bundle = next(
        (p for p in macos_bundle_candidates if os.path.exists(p)), ""
    )
    if macos_bundle:
      dest_bundles = os.path.join(resources_dir, "_aether", "bundles")
      os.makedirs(dest_bundles, exist_ok=True)
      try:
        shutil.copyfile(
            macos_bundle, os.path.join(dest_bundles, "bundle.macos.latest.pb")
        )
        shutil.copyfile(macos_bundle, os.path.join(dest_bundles, "latest.pb"))
        shutil.copyfile(macos_bundle, os.path.join(resources_dir, "latest.pb"))
        shutil.copyfile(macos_bundle, os.path.join(resources_dir, "main.pb"))
        shutil.copyfile(macos_bundle, os.path.join(dest_macos, "main.pb"))
      except OSError:
        pass
    else:
      for pb_name in ["main.pb", "index.pb", "latest_eager.pb", "latest.pb"]:
        cand_pb = os.path.join(dist_dir, pb_name)
        if os.path.exists(cand_pb):
          try:
            shutil.copyfile(cand_pb, os.path.join(resources_dir, pb_name))
            shutil.copyfile(cand_pb, os.path.join(dest_macos, pb_name))
            if not os.path.exists(os.path.join(resources_dir, "main.pb")):
              shutil.copyfile(cand_pb, os.path.join(resources_dir, "main.pb"))
              shutil.copyfile(cand_pb, os.path.join(dest_macos, "main.pb"))
          except OSError:
            pass

    macos_seed = os.path.join(
        dist_dir, "_aether", "bundles", "aether_seed.macos.pb"
    )
    ios_seed = os.path.join(
        dist_dir, "_aether", "bundles", "aether_seed.ios.pb"
    )
    seed_src = (
        macos_seed
        if os.path.exists(macos_seed)
        else (ios_seed if os.path.exists(ios_seed) else "")
    )
    if seed_src:
      shutil.copyfile(seed_src, os.path.join(resources_dir, "aether_seed.pb"))
      aether_seed_dir = os.path.join(resources_dir, "aether")
      os.makedirs(aether_seed_dir, exist_ok=True)
      shutil.copyfile(seed_src, os.path.join(aether_seed_dir, "seed.pb"))

    icons_pb = os.path.join(dist_dir, "_aether", "bundles", "aether_icons.pb")
    if os.path.exists(icons_pb):
      shutil.copyfile(icons_pb, os.path.join(resources_dir, "AetherIcons.pb"))


def prebuild_app(app_target: str, clean: bool = False) -> bool:
  """Generates and hydrates native mobile harnesses (android and ios) for an existing app."""
  project_root = find_project_root()

  env_config = os.environ.get("AETHER_APP_CONFIG")
  if env_config and os.path.exists(env_config):
    abs_app_dir = os.path.dirname(os.path.abspath(env_config))
    config_path = os.path.abspath(env_config)
  else:
    abs_app_dir = os.path.abspath(app_target)
    if os.path.isfile(abs_app_dir) and abs_app_dir.endswith(".json"):
      config_path = abs_app_dir
      abs_app_dir = os.path.dirname(config_path)
    else:
      config_path = os.path.join(abs_app_dir, "aether_app_config.json")
      if not os.path.exists(config_path):
        fallback = os.path.join(project_root, "apps", "aetherux", "aether_app_config.json")
        if os.path.exists(fallback):
          config_path = fallback
          abs_app_dir = os.path.dirname(fallback)

  if not os.path.exists(config_path):
    print(f"❌ [Prebuild Error] aether_app_config.json not found in: {abs_app_dir}")
    return False

  try:
    with open(config_path, "r", encoding="utf-8") as f:
      config = json.load(f)
  except Exception as e:
    print(f"❌ [Prebuild Error] Failed to read aether_app_config.json: {e}")
    return False

  app_name = config.get("name", os.path.basename(abs_app_dir))
  default_route = config.get("default_route", "/index")

  print(f"\n🚀 [Prebuild] Staging native mobile harnesses for '{app_name}'...")

  out_root = os.environ.get("AETHER_OUT_ROOT", os.path.join(project_root, "bazel-bin"))
  rel_app_dir = os.path.relpath(abs_app_dir, project_root)
  if rel_app_dir.startswith(".."):
    rel_app_dir = os.path.join("apps", os.path.basename(abs_app_dir))
  out_app_dir = os.path.join(out_root, rel_app_dir)

  packages = resolve_native_view_packages(abs_app_dir, config, out_app_dir)
  if packages is None:
    return False
  try:
    staged_packages = native_view_packages.filter_client_runtime_packages(
        packages,
        [
            resolve_mobile_dist_dir(abs_app_dir, out_app_dir),
            os.path.join(abs_app_dir, "dist"),
        ],
    )
  except native_view_packages.PackageError as e:
    print(f"❌ [Prebuild Error] {e}")
    return False

  try:
    active_platforms = set(native_view_packages.configured_platforms(config))
  except native_view_packages.PackageError as e:
    print(f"❌ [Prebuild Error] {e}")
    return False
  env_target_platform = (
      os.environ.get("AETHER_TARGET_PLATFORM", "").strip().lower()
  )
  if env_target_platform in ("flutter", "macos"):
    active_platforms.add(env_target_platform)
  if isinstance(config.get("macos"), dict):
    active_platforms.add("macos")

  template_android = os.path.join(project_root, "client", "android", "harness")
  template_ios = os.path.join(project_root, "client", "ios", "harness")

  dest_android = os.path.join(out_app_dir, "android")
  dest_ios = os.path.join(out_app_dir, "ios")
  dest_macos = os.path.join(out_app_dir, "macos")
  dest_flutter = os.path.join(out_app_dir, "flutter")

  # 1. Android Harness
  if "android" in active_platforms:
    if os.path.exists(dest_android) and clean:
      _make_tree_writable(dest_android)
      shutil.rmtree(dest_android)
    elif os.path.exists(dest_android):
      _make_tree_writable(dest_android)
      java_src_dir = os.path.join(dest_android, "app", "src", "main", "java")
      if os.path.exists(java_src_dir):
        shutil.rmtree(java_src_dir, ignore_errors=True)
    if os.path.exists(template_android):
      for root, dirs, files in os.walk(template_android):
        dirs[:] = [d for d in dirs if d != "test"]
        rel = os.path.relpath(root, template_android)
        dest_d = dest_android if rel == "." else os.path.join(dest_android, rel)
        os.makedirs(dest_d, exist_ok=True)
        for f in files:
          if f == "BUILD":
            continue
          sf = os.path.join(root, f)
          df = os.path.join(dest_d, f)
          _copy_writable(sf, df)

    if os.path.exists(dest_android):
      root_gradlew = os.path.join(project_root, "gradlew")
      if os.path.exists(root_gradlew) and not os.path.exists(
          os.path.join(dest_android, "gradlew")
      ):
        try:
          shutil.copy2(root_gradlew, os.path.join(dest_android, "gradlew"))
          os.chmod(os.path.join(dest_android, "gradlew"), 0o755)
        except Exception:
          pass
      root_gradle_wrapper = os.path.join(project_root, "gradle", "wrapper")
      dest_gradle_wrapper = os.path.join(dest_android, "gradle", "wrapper")
      if os.path.exists(root_gradle_wrapper):
        os.makedirs(dest_gradle_wrapper, exist_ok=True)
        for wf in os.listdir(root_gradle_wrapper):
          src_wf = os.path.join(root_gradle_wrapper, wf)
          dst_wf = os.path.join(dest_gradle_wrapper, wf)
          if os.path.isfile(src_wf) and (
              not os.path.exists(dst_wf)
              or os.path.getmtime(src_wf) > os.path.getmtime(dst_wf)
          ):
            try:
              shutil.copy2(src_wf, dst_wf)
            except Exception:
              pass

      # Stage app branding strings
      stage_app_strings(dest_android, config, app_name)

      # A developer host claims open links; any other app claims none
      stage_android_open_links(dest_android, config)

      # Stage dynamic network configuration
      stage_network_config(abs_app_dir, project_root, dest_android, config)

      # Stage native view packages (resolved above)
      stage_native_views_and_registry(
          abs_app_dir, dest_android, staged_packages, config
      )

      # Stage app host functions (src/host_functions/android.kt) or default
      stage_host_functions(abs_app_dir, dest_android, "android")

      # Stage the Aether core library: lean (no Boa) when scripting is disabled.
      # `AETHER_SCRIPTING` carries a `bin/aether build --scripting` override.
      scripting = os.environ.get("AETHER_SCRIPTING") or config.get(
          "scripting", True
      )
      stage_android_core_library(
          dest_android,
          out_root,
          build_common.scripting_setting_enabled(scripting),
      )

      # Stage pre-compiled bundles & assets
      mobile_dist = resolve_mobile_dist_dir(abs_app_dir, out_app_dir)
      stage_mobile_assets(abs_app_dir, dest_android, mobile_dist)
      remote_used = _bundle_uses_remote_playback(abs_app_dir, out_app_dir)
      stage_android_media(
          dest_android, config, remote_playback_used=remote_used
      )
      stage_android_viewfinder(dest_android, config, mobile_dist)
      stage_android_notifications(dest_android, config)
      stage_android_app_functions(dest_android, mobile_dist, config)
      staged_bundle = os.path.join(
          dest_android,
          "app",
          "src",
          "main",
          "assets",
          "_aether",
          "bundles",
          "bundle.android.latest.pb",
      )
      if not os.path.exists(staged_bundle):
        # Without it the app has no installed routes; navigation needs server.
        print(
            f"  ⚠️  No Android route bundle in {mobile_dist}; run"
            " `bin/aether build` first."
        )

      print(
          "  ✓ Hydrated Android Compose Harness:"
          f" {os.path.relpath(dest_android, os.getcwd())}"
      )

  # 2. iOS Harness
  if "ios" in active_platforms:
    if os.path.exists(dest_ios) and clean:
      _make_tree_writable(dest_ios)
      shutil.rmtree(dest_ios)
    elif os.path.exists(dest_ios):
      _make_tree_writable(dest_ios)
    if os.path.exists(template_ios):
      for root, dirs, files in os.walk(template_ios):
        dirs[:] = [d for d in dirs if d != "test"]
        rel = os.path.relpath(root, template_ios)
        dest_d = dest_ios if rel == "." else os.path.join(dest_ios, rel)
        os.makedirs(dest_d, exist_ok=True)
        for f in files:
          if f == "BUILD":
            continue
          sf = os.path.join(root, f)
          df = os.path.join(dest_d, f)
          _copy_writable(sf, df)

    if os.path.exists(dest_ios):
      ios_product_name = app_product_name(config, app_name, platform="ios")
      stage_apple_app_entry(dest_ios, ios_product_name)

      # Stage app branding plist
      stage_ios_app_plist(dest_ios, config, app_name)

      # A developer host claims open links; any other app claims none
      stage_ios_open_links(dest_ios, config, app_name)

      # Stage dynamic network configuration
      stage_ios_network_config(abs_app_dir, project_root, dest_ios, config)

      # Stage native view packages (resolved above)
      stage_ios_native_views_and_registry(
          abs_app_dir, dest_ios, staged_packages, config, app_name
      )

      # Stage app host functions (src/host_functions/ios.swift) or default
      stage_host_functions(abs_app_dir, dest_ios, "ios")

      # Stage the Aether core library: lean (no Boa) when scripting is disabled.
      # `AETHER_SCRIPTING` carries a `bin/aether build --scripting` override.
      scripting = os.environ.get("AETHER_SCRIPTING") or config.get(
          "scripting", True
      )
      ios_scripting_enabled = build_common.scripting_setting_enabled(scripting)
      stage_ios_core_library(dest_ios, out_root, ios_scripting_enabled)
      stage_apple_sdk_and_bindings(
          project_root, dest_ios, out_root, "ios", ios_scripting_enabled
      )

      # Stage pre-compiled bundles & assets
      stage_ios_mobile_assets(
          abs_app_dir,
          dest_ios,
          resolve_mobile_dist_dir(abs_app_dir, out_app_dir),
      )
      stage_ios_media(
          dest_ios,
          config,
          remote_playback_used=_bundle_uses_remote_playback(
              abs_app_dir, out_app_dir
          ),
      )
      stage_ios_notifications(dest_ios, config, app_name)
      stage_ios_app_intents(
          dest_ios, resolve_mobile_dist_dir(abs_app_dir, out_app_dir)
      )
      generate_mobile_icons(
          abs_app_dir,
          app_name=app_name,
          out_app_dir=out_app_dir,
          active_platforms=active_platforms,
      )
      stage_ios_xcodeproj(
          dest_ios,
          config,
          app_name,
          packages=staged_packages,
          scripting_enabled=ios_scripting_enabled,
      )

      print(
          "  ✓ Hydrated iOS SwiftUI Harness:"
          f" {os.path.relpath(dest_ios, os.getcwd())}"
      )

  # 3. macOS Harness (opt-in via "platforms" in aether_app_config.json)
  if "macos" in active_platforms:
    if os.path.exists(dest_macos) and clean:
      _make_tree_writable(dest_macos)
      shutil.rmtree(dest_macos)
    elif os.path.exists(dest_macos):
      _make_tree_writable(dest_macos)
    if os.path.exists(template_ios):
      for root, dirs, files in os.walk(template_ios):
        dirs[:] = [d for d in dirs if d != "test"]
        rel = os.path.relpath(root, template_ios)
        dest_d = dest_macos if rel == "." else os.path.join(dest_macos, rel)
        os.makedirs(dest_d, exist_ok=True)
        for f in files:
          if f == "BUILD":
            continue
          sf = os.path.join(root, f)
          df = os.path.join(dest_d, f)
          _copy_writable(sf, df)

    if os.path.exists(dest_macos):
      macos_product_name = app_product_name(config, app_name, platform="macos")
      stage_apple_app_entry(dest_macos, macos_product_name)
      stage_macos_app_plist(dest_macos, config, app_name)
      stage_ios_open_links(dest_macos, config, app_name)
      stage_macos_network_config(abs_app_dir, project_root, dest_macos, config)
      stage_macos_native_views_and_registry(
          abs_app_dir, dest_macos, staged_packages, config, app_name
      )
      stage_host_functions(abs_app_dir, dest_macos, "macos")
      scripting = os.environ.get("AETHER_SCRIPTING") or config.get(
          "scripting", True
      )
      macos_scripting_enabled = build_common.scripting_setting_enabled(
          scripting
      )
      stage_macos_core_library(
          dest_macos,
          out_root,
          macos_scripting_enabled,
      )
      stage_apple_sdk_and_bindings(
          project_root, dest_macos, out_root, "macos", macos_scripting_enabled
      )
      stage_macos_mobile_assets(
          abs_app_dir,
          dest_macos,
          resolve_mobile_dist_dir(abs_app_dir, out_app_dir),
      )
      stage_ios_notifications(dest_macos, config, app_name)
      print(
          "  ✓ Hydrated macOS SwiftUI Harness:"
          f" {os.path.relpath(dest_macos, os.getcwd())}"
      )

  # 4. Flutter Client Package (delegated to client/flutter/tools/stage_flutter)
  if "flutter" in active_platforms:
    scripting = os.environ.get("AETHER_SCRIPTING") or config.get(
        "scripting", True
    )
    stage_flutter = _load_stage_flutter(project_root)
    stage_flutter.stage_flutter_app(
        abs_app_dir,
        dest_flutter,
        staged_packages,
        config,
        project_root=project_root,
        out_root=out_root,
        dist_dir=resolve_mobile_dist_dir(abs_app_dir, out_app_dir),
        scripting_enabled=build_common.scripting_setting_enabled(scripting),
        mode=route_mode(),
        clean=clean,
    )

  # 5. Mobile Icons (Android when iOS did not already run icon generation above)
  if "android" in active_platforms and not (
      "ios" in active_platforms and os.path.exists(dest_ios)
  ):
    generate_mobile_icons(
        abs_app_dir,
        app_name=app_name,
        out_app_dir=out_app_dir,
        active_platforms=active_platforms,
    )

  print(
      "\n🎉 [Prebuild Complete] Harnesses ready in"
      f" {os.path.relpath(abs_app_dir, os.getcwd())}\n"
  )
  return True


def generate_mobile_icons(
    abs_app_dir: str,
    app_name: str = "Aether App",
    out_app_dir: str | None = None,
    active_platforms: set[str] | None = None,
) -> bool:
  """Generates multiplatform launcher and web favicon assets for `abs_app_dir`."""
  try:
    project_root = find_project_root()
    tools_dir = os.path.join(project_root, "tools")
    if tools_dir not in sys.path:
      sys.path.insert(0, tools_dir)
    import icon_generator  # pyrefly: ignore[missing-import]  # pylint: disable=g-import-not-at-top

    if not icon_generator._resolve_app_icon_svg(abs_app_dir):  # pylint: disable=protected-access
      return False
    if not out_app_dir:
      out_root = os.environ.get(
          "AETHER_OUT_ROOT", os.path.join(project_root, "bazel-bin")
      )
      rel_app_dir = os.path.relpath(abs_app_dir, project_root)
      if rel_app_dir.startswith(".."):
        rel_app_dir = os.path.join("apps", os.path.basename(abs_app_dir))
      out_app_dir = os.path.join(out_root, rel_app_dir)
    dist_dir_name = os.path.join(out_app_dir, "dist")
    icon_generator.generate_all_icons(
        abs_app_dir,
        app_name,
        dist_dir_name=dist_dir_name,
        active_platforms=active_platforms,
    )
    return True
  except Exception as e:
    print(f"⚠️ [Scaffolder Warning] Failed generating icons: {e}")
    return False


def prompt_user_options(
    target_dir: str | None,
    dialect: str | None,
    name: str | None,
) -> tuple[str, str, str | None]:
  """Prompts interactively for missing scaffolding options when run in a TTY."""
  is_interactive = sys.stdin.isatty() and sys.stdout.isatty()

  # 1. Project Directory / Name
  if not target_dir:
    if is_interactive:
      print("\n✨ Welcome to AetherUX Project Scaffolder!\n")
      try:
        user_input = input("? Project path or directory name [apps/my-aether-app]: ").strip()
      except (KeyboardInterrupt, EOFError):
        print("\nAborted.")
        sys.exit(1)
      if not user_input:
        target_dir = "apps/my-aether-app"
      else:
        project_root = find_project_root()
        if (
            not os.path.isabs(user_input)
            and "/" not in user_input
            and os.path.isdir(os.path.join(project_root, "apps"))
        ):
          target_dir = os.path.join("apps", user_input)
        else:
          target_dir = user_input
    else:
      target_dir = "apps/my-aether-app"

  # 2. Primary Authoring Dialect (Compose, SwiftUI, JSX, Flutter)
  if not dialect:
    if is_interactive:
      print("\n? Select primary authoring dialect:")
      print("  1) Compose  (Kotlin Compose DSL, pure-Rust compiler) [default]")
      print("  2) SwiftUI  (SwiftUI DSL, pure-Rust compiler)")
      print("  3) JSX      (TypeScript / JSX, pure-Rust compiler)")
      print("  4) Flutter  (Flutter / Dart DSL, pure-Rust compiler)")
      try:
        choice = input("Dialect [1]: ").strip().lower()
      except (KeyboardInterrupt, EOFError):
        print("\nAborted.")
        sys.exit(1)
      if choice in ("2", "swiftui", "swift"):
        dialect = "swiftui"
      elif choice in ("3", "jsx", "tsx"):
        dialect = "jsx"
      elif choice in ("4", "flutter", "dart"):
        dialect = "flutter"
      else:
        dialect = "compose"
    else:
      dialect = "compose"
  else:
    dialect = normalize_dialect(dialect)

  return target_dir, dialect, name


def main():
  parser = argparse.ArgumentParser(
      description="Scaffold or prebuild an Aether application."
  )
  parser.add_argument(
      "target_dir", nargs="?", default=None, help="Target directory for the app"
  )
  parser.add_argument(
      "--app", help="Alias for target app directory", default=None
  )
  parser.add_argument(
      "--name", help="Custom name for the application", default=None
  )
  parser.add_argument(
      "--dialect",
      "-d",
      help=(
          "Primary authoring dialect: compose (default, aliases kt/kotlin),"
          " swiftui (alias swift), jsx (alias tsx), or flutter (alias dart)"
      ),
      default=None,
      choices=[
          "compose",
          "kt",
          "kotlin",
          "swiftui",
          "swift",
          "jsx",
          "tsx",
          "flutter",
          "dart",
      ],
  )
  parser.add_argument(
      "--compose",
      "--kotlin",
      dest="compose",
      help="Scaffold using Compose dialect (alias for --dialect=compose)",
      action="store_true",
  )
  parser.add_argument(
      "--swiftui",
      "--swift",
      dest="swiftui",
      help="Scaffold using SwiftUI dialect (alias for --dialect=swiftui)",
      action="store_true",
  )
  parser.add_argument(
      "--jsx",
      "--no-kotlin",
      dest="jsx",
      help="Scaffold using JSX dialect (alias for --dialect=jsx)",
      action="store_true",
  )
  parser.add_argument(
      "--flutter",
      "--dart",
      dest="flutter",
      help="Scaffold using Flutter dialect (alias for --dialect=flutter)",
      action="store_true",
  )
  parser.add_argument(
      "--template",
      "-t",
      help="Template starter kit to use (blank, docs)",
      default="blank",
  )
  parser.add_argument(
      "--platform",
      help=(
          "Target client platform preset when scaffolding a new app: 'all'"
          " (Android + iOS + Web) or 'flutter' (Flutter + Web)"
      ),
      choices=["all", "flutter"],
      default=None,
  )
  parser.add_argument(
      "--force",
      "-f",
      help="Force overwrite existing directory",
      action="store_true",
  )
  parser.add_argument(
      "--prebuild",
      help="Scaffold mobile harnesses (android and ios) for existing app",
      action="store_true",
  )
  parser.add_argument(
      "--clean",
      help="Clean existing mobile harnesses before prebuilding",
      action="store_true",
  )
  parser.add_argument(
      "--mode",
      help=(
          "How the mobile harnesses resolve routes: dev (dev server first) or"
          " production (installed copy first). Defaults to $AETHER_MODE, else"
          " dev (or production when $AETHER_PROD / $AETHER_RELEASE is set)."
      ),
      choices=["dev", "development", "production", "prod"],
      default=None,
  )
  parser.add_argument(
      "--native-view-env",
      action="append",
      default=[],
      metavar="NAME=PATH",
      help=(
          "Sets a native view package's local-checkout variable (its"
          " manifest's `android.maven_local.local_path_env` or an `spm`"
          " entry's `local_path_env`) so the harnesses build the package's"
          " engine from PATH instead of its published artifacts. Repeatable."
      ),
  )

  args = parser.parse_args()
  if args.mode:
    os.environ["AETHER_MODE"] = args.mode
  for assignment in args.native_view_env:
    env_name, sep, env_path = assignment.partition("=")
    if not sep or not env_name or not env_path:
      parser.error(f"--native-view-env expects NAME=PATH, got {assignment!r}")
    os.environ[env_name] = os.path.abspath(env_path)

  target = args.app or args.target_dir

  if args.prebuild:
    success = prebuild_app(target or ".", args.clean)
  else:
    dialect = args.dialect
    if args.compose:
      dialect = "compose"
    elif args.swiftui:
      dialect = "swiftui"
    elif args.jsx:
      dialect = "jsx"
    elif args.flutter:
      dialect = "flutter"

    target, dialect, name = prompt_user_options(target, dialect, args.name)
    success = scaffold_app(
        target_dir=target,
        custom_name=name,
        force=args.force,
        template=args.template,
        dialect=dialect,
        platform=args.platform,
    )
  sys.exit(0 if success else 1)


if __name__ == "__main__":
  main()
