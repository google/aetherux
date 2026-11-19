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

"""Modular Flutter client package stager for AetherUX (`<app>/flutter/`).

Kept under `client/flutter/tools/` (Decision 6) so shared `tools/*.py` only need
thin delegation hooks when `"flutter"` is an active platform.
"""

from __future__ import annotations

import importlib.util
import json
import os
import re
import shutil
import sys
from typing import Any

_MONOREPO_SDK_IMPORT_RE = re.compile(
    r"package:[A-Za-z0-9_.]+\.client\.flutter\.sdk/"
)
_OSS_SDK_PREFIX = "package:aether_flutter/"

_PUBSPEC_DEPS_BEGIN = "# BEGIN AETHER_NATIVE_VIEW_DEPS"
_PUBSPEC_DEPS_END = "# END AETHER_NATIVE_VIEW_DEPS"

FLUTTER_CORE_STEMS: dict[bool, str] = {
    True: "libaether_client_core_flutter_shared",
    False: "libaether_client_core_flutter_shared_lean",
}
_SHARED_EXTENSIONS = (".so", ".dylib", ".dll")


def _load_native_view_packages(project_root: str | None = None) -> Any:
  """Loads `tools/native_view_packages.py` without requiring a package root."""
  if "native_view_packages" in sys.modules:
    return sys.modules["native_view_packages"]
  this_dir = os.path.dirname(os.path.abspath(__file__))
  root = project_root or os.path.abspath(
      os.path.join(this_dir, "..", "..", "..")
  )
  nvp_path = os.path.join(root, "tools", "native_view_packages.py")
  spec = importlib.util.spec_from_file_location(
      "native_view_packages", nvp_path
  )
  if spec is None or spec.loader is None:
    raise ImportError(f"tools/native_view_packages.py not found at {nvp_path}")
  module = importlib.util.module_from_spec(spec)
  sys.modules[spec.name] = module
  spec.loader.exec_module(module)
  return module


FLUTTER_AGENT_TOOLS_FILE = os.path.join(
    "lib", "mcp", "aether_generated_tools.dart"
)


def _load_agent_tools_codegen(project_root: str | None = None) -> Any:
  """Loads `tools/agent_tools_codegen.py` without requiring a package root."""
  if "agent_tools_codegen" in sys.modules:
    return sys.modules["agent_tools_codegen"]
  this_dir = os.path.dirname(os.path.abspath(__file__))
  root = project_root or os.path.abspath(
      os.path.join(this_dir, "..", "..", "..")
  )
  path = os.path.join(root, "tools", "agent_tools_codegen.py")
  spec = importlib.util.spec_from_file_location("agent_tools_codegen", path)
  if spec is None or spec.loader is None:
    raise ImportError(f"tools/agent_tools_codegen.py not found at {path}")
  module = importlib.util.module_from_spec(spec)
  sys.modules[spec.name] = module
  spec.loader.exec_module(module)
  return module


def stage_flutter_agent_tools(
    dest_flutter: str, dist_dir: str, *, project_root: str | None = None
) -> list[dict[str, Any]]:
  """Writes `lib/mcp/aether_generated_tools.dart` from the app's agent tools.

  The descriptors (`AetherGeneratedTools.all`) list every `useTool` of the
  app's screens (`dist/_aether/agent_tools.json`) for the host app to register
  with the OS agent surface; calls go to `AgentToolBridge.active` (or the
  `com.google.aetherux/agent_tools` method channel). The file is removed when
  no screen declares a tool.

  Args:
    dest_flutter: The staged Flutter package.
    dist_dir: The app's compiled dist/ directory.
    project_root: The AetherUX checkout (defaults to this file's).

  Returns:
    The tools staged.
  """
  codegen = _load_agent_tools_codegen(project_root)
  path = os.path.join(dest_flutter, FLUTTER_AGENT_TOOLS_FILE)
  if os.path.exists(path):
    os.remove(path)
  tools = codegen.read_agent_tools_manifest(dist_dir)
  if not tools:
    return []
  os.makedirs(os.path.dirname(path), exist_ok=True)
  with open(path, "w", encoding="utf-8") as f:
    f.write(codegen.dart_tool_descriptors(tools))
  print(f"  ✓ [Agent Tools] {len(tools)} tool(s) staged for Flutter.")
  return tools


def package_dir_name(pkg: Any) -> str:
  """Filesystem-safe folder name for a package (`@aether/lottie` -> `aether_lottie`)."""
  return re.sub(r"[^A-Za-z0-9_]+", "_", pkg.name.lstrip("@")).strip("_")


def rewrite_sdk_imports_for_oss(source: str) -> str:
  """Rewrites monorepo Dart SDK package URIs to `package:aether_flutter/`."""
  return _MONOREPO_SDK_IMPORT_RE.sub(_OSS_SDK_PREFIX, source)


def _rel_flutter_source(pkg_root: str, src_path: str) -> str:
  """Relative path inside `lib/native/<pkg_dir>/` preserving subdirectory structure."""
  rel = os.path.relpath(src_path, pkg_root).replace(os.sep, "/")
  if rel.startswith("flutter/"):
    rel = rel[len("flutter/") :]
  return rel


def _resolve_dart_entry_and_symbol(pkg: Any) -> tuple[str, str]:
  """Returns `(import_uri, function_name)` for a package implementing `flutter`."""
  raw_reg = (pkg.register_symbol("flutter") or "").strip()
  pkg_dir = package_dir_name(pkg)
  if ":" in raw_reg and not raw_reg.startswith("package:"):
    rel_file, fn_name = raw_reg.rsplit(":", 1)
    rel_clean = rel_file.strip().lstrip("./").replace(os.sep, "/")
    if rel_clean.startswith("flutter/"):
      rel_clean = rel_clean[len("flutter/") :]
    return f"{pkg_dir}/{rel_clean}", fn_name.strip()
  if raw_reg.startswith("package:") and ":" in raw_reg[len("package:") :]:
    idx = raw_reg.rfind(":")
    return raw_reg[:idx].strip(), raw_reg[idx + 1 :].strip()

  fn_name = raw_reg
  sources = pkg.sources("flutter")
  chosen_rel = (
      _rel_flutter_source(pkg.root, sources[0]) if sources else "flutter.dart"
  )
  for src in sources:
    try:
      with open(src, "r", encoding="utf-8") as f:
        text = f.read()
      if re.search(rf"\b{re.escape(fn_name)}\s*\(", text):
        chosen_rel = _rel_flutter_source(pkg.root, src)
        break
    except OSError:
      continue
  return f"{pkg_dir}/{chosen_rel}", fn_name


def dart_registry(
    packages: list[Any],
    sdk_import: str = "package:aether_flutter/aether_flutter.dart",
) -> str:
  """Generates `lib/native/native_views_registry.dart` for linked Flutter views."""
  flutter_pkgs = [p for p in packages if p.implements("flutter")]
  imports: list[str] = [f"import '{sdk_import}';"]
  calls: list[str] = []

  for idx, pkg in enumerate(flutter_pkgs):
    import_uri, fn_name = _resolve_dart_entry_and_symbol(pkg)
    alias = f"_nv{idx}"
    imports.append(f"import '{import_uri}' as {alias};")
    calls.append(f"  {alias}.{fn_name}(registry); // {pkg.name}@{pkg.version}")

  imports_block = "\n".join(imports)
  if calls:
    body = "{\n" + "\n".join(calls) + "\n}"
  else:
    body = "{}"

  return (
      "// Generated by stage_flutter.py — do not edit by hand.\n\n"
      f"{imports_block}\n\n"
      "/// Registers all linked Aether native view packages onto [registry].\n"
      f"void registerAllNativeViews(NativeViewRegistry registry) {body}\n"
  )


def dart_default_host_functions(
    sdk_import: str = "package:aether_flutter/aether_flutter.dart",
) -> str:
  """Default `lib/host/app_host_functions.dart` when app defines no `flutter.dart`."""
  return (
      "// Generated by stage_flutter.py — do not edit by hand.\n\n"
      f"import '{sdk_import}';\n\n"
      "/// Application-specific host functions.\n"
      "final class AppHostFunctions {\n"
      "  const AppHostFunctions._();\n\n"
      "  /// Registers application host callbacks on [controller].\n"
      "  static void registerAll(RuntimeController controller) {}\n"
      "}\n"
  )


def _expand_dep_value(val: Any, nvp: Any) -> Any:
  """Expands `${ENV_VAR}` references inside a `pubspec_deps` entry."""
  if isinstance(val, str):
    if "${" in val:
      expanded = nvp.expand_env_path(val)
      return expanded if expanded is not None else ""
    return val
  if isinstance(val, dict):
    out: dict[str, Any] = {}
    for k, v in val.items():
      ev = _expand_dep_value(v, nvp)
      if not ev and isinstance(v, str) and "${" in v:
        return None
      out[k] = ev
    return out
  return val


def pubspec_dependencies_yaml(
    packages: list[Any], project_root: str | None = None
) -> str:
  """Renders YAML lines for `pubspec_deps` across packages implementing `flutter`."""
  nvp = _load_native_view_packages(project_root)
  merged: dict[str, Any] = {}
  for pkg in packages:
    if not pkg.implements("flutter"):
      continue
    deps = pkg.manifest.get("flutter", {}).get("pubspec_deps") or {}
    if not isinstance(deps, dict):
      continue
    for dep_name, spec in sorted(deps.items()):
      expanded = _expand_dep_value(spec, nvp)
      if expanded is None or not expanded:
        continue
      merged[dep_name] = expanded

  lines: list[str] = []
  for dep_name, spec in sorted(merged.items()):
    if isinstance(spec, str):
      lines.append(f"  {dep_name}: {json.dumps(spec)}")
    elif isinstance(spec, dict):
      lines.append(f"  {dep_name}:")
      for sub_k, sub_v in sorted(spec.items()):
        if isinstance(sub_v, str):
          lines.append(f"    {sub_k}: {json.dumps(sub_v)}")
        else:
          lines.append(f"    {sub_k}: {sub_v}")
  return "\n".join(lines)


def _update_pubspec_deps_block(pubspec_path: str, deps_yaml: str) -> None:
  """Replaces the managed `# BEGIN AETHER_NATIVE_VIEW_DEPS` block in `pubspec.yaml`."""
  if not os.path.isfile(pubspec_path):
    return
  with open(pubspec_path, "r", encoding="utf-8") as f:
    content = f.read()

  pattern = re.compile(
      rf"{re.escape(_PUBSPEC_DEPS_BEGIN)}.*?{re.escape(_PUBSPEC_DEPS_END)}",
      re.DOTALL,
  )
  replacement = (
      f"{_PUBSPEC_DEPS_BEGIN}\n{deps_yaml}\n{_PUBSPEC_DEPS_END}"
      if deps_yaml
      else f"{_PUBSPEC_DEPS_BEGIN}\n{_PUBSPEC_DEPS_END}"
  )
  if pattern.search(content):
    updated = pattern.sub(replacement, content, count=1)
  else:
    updated = content.rstrip() + "\n" + replacement + "\n"
  with open(pubspec_path, "w", encoding="utf-8") as f:
    f.write(updated)


def stage_flutter_native_views_and_registry(
    abs_app_dir: str,
    dest_flutter: str,
    packages: list[Any],
    config: dict[str, Any],
    project_root: str | None = None,
) -> None:
  """Stages each package's Flutter `.dart` sources, registry, stamp, and pubspec deps."""
  del abs_app_dir  # Kept symmetric with Android/iOS stager signatures.
  nvp = _load_native_view_packages(project_root)

  native_dir = os.path.join(dest_flutter, "lib", "native")
  if os.path.exists(native_dir):
    shutil.rmtree(native_dir)
  os.makedirs(native_dir, exist_ok=True)

  for pkg in packages:
    if not pkg.implements("flutter"):
      print(
          f"  ⏭️  {pkg.name}: no Flutter implementation (renders its fallback)"
      )
      continue
    pkg_dir = os.path.join(native_dir, package_dir_name(pkg))
    os.makedirs(pkg_dir, exist_ok=True)
    for src in pkg.sources("flutter"):
      with open(src, "r", encoding="utf-8") as sf:
        src_text = rewrite_sdk_imports_for_oss(sf.read())
      rel_dst = _rel_flutter_source(pkg.root, src)
      dst_path = os.path.join(pkg_dir, *rel_dst.split("/"))
      os.makedirs(os.path.dirname(dst_path), exist_ok=True)
      with open(dst_path, "w", encoding="utf-8") as df:
        df.write(src_text)
    print(
        f"  ✓ Bundled Flutter native view {pkg.name}@{pkg.version}"
        f" ({pkg.component})"
    )

  registry_path = os.path.join(native_dir, "native_views_registry.dart")
  with open(registry_path, "w", encoding="utf-8") as f:
    f.write(dart_registry(packages))

  stamp = nvp.stamp_data(
      packages,
      "flutter",
      nvp.client_version_for(config, "flutter"),
  )
  assets_dir = os.path.join(dest_flutter, "assets")
  os.makedirs(assets_dir, exist_ok=True)
  with open(
      os.path.join(assets_dir, "aether_native_views.json"),
      "w",
      encoding="utf-8",
  ) as f:
    json.dump(stamp, f, indent=2, sort_keys=True)
    f.write("\n")

  deps_yaml = pubspec_dependencies_yaml(packages, project_root)
  _update_pubspec_deps_block(
      os.path.join(dest_flutter, "pubspec.yaml"), deps_yaml
  )


def stage_flutter_host_functions(abs_app_dir: str, dest_flutter: str) -> None:
  """Stages `src/host_functions/flutter.dart`, or writes the empty default."""
  host_dir = os.path.join(dest_flutter, "lib", "host")
  if os.path.exists(host_dir):
    shutil.rmtree(host_dir)
  os.makedirs(host_dir, exist_ok=True)

  src = os.path.join(abs_app_dir, "src", "host_functions", "flutter.dart")
  dest_file = os.path.join(host_dir, "app_host_functions.dart")
  if os.path.isfile(src):
    with open(src, "r", encoding="utf-8") as sf:
      text = rewrite_sdk_imports_for_oss(sf.read())
    with open(dest_file, "w", encoding="utf-8") as df:
      df.write(text)
    print("  ✓ Bundled host functions (src/host_functions/flutter.dart)")
  else:
    with open(dest_file, "w", encoding="utf-8") as df:
      df.write(dart_default_host_functions())


def stage_flutter_network_config(
    abs_app_dir: str,
    project_root: str,
    dest_flutter: str,
    config: dict[str, Any],
    mode: str = "production",
) -> None:
  """Writes `assets/aether_network_config.json` for Flutter."""
  del abs_app_dir
  nvp = _load_native_view_packages(project_root)
  srv_node = config.get("server", {})
  raw_host = srv_node.get("host", "127.0.0.1")
  port = srv_node.get("port", 8080)
  host = "127.0.0.1" if raw_host == "0.0.0.0" else raw_host
  default_route = config.get("default_route", "/index")

  assets_dir = os.path.join(dest_flutter, "assets")
  os.makedirs(assets_dir, exist_ok=True)
  net_config = {
      "host": host,
      "port": port,
      "subscribe_path": "/_aether/api/v1/subscribe",
      "default_route": default_route,
      "client_version": nvp.client_version_for(config, "flutter"),
      "mode": mode,
  }
  with open(
      os.path.join(assets_dir, "aether_network_config.json"),
      "w",
      encoding="utf-8",
  ) as f:
    json.dump(net_config, f, indent=2)
    f.write("\n")


def stage_flutter_core_library(
    dest_flutter: str, out_root: str, scripting_enabled: bool
) -> bool:
  """Stages `libaether_client_core_flutter_shared{,_lean}.{so,dylib,dll}`.

  Removes the opposite variant so toggling `scripting` never ships both.

  Args:
    dest_flutter: Destination `<app>/flutter` package directory.
    out_root: Build output root directory containing `client/core/flutter/`.
    scripting_enabled: Whether JS scripting (`Boa`) is enabled for the app.

  Returns:
    True if a built host shared library was found and staged.
  """
  wanted_stem = FLUTTER_CORE_STEMS[scripting_enabled]
  native_lib_dir = os.path.join(dest_flutter, "native")
  os.makedirs(native_lib_dir, exist_ok=True)

  for stem in FLUTTER_CORE_STEMS.values():
    for ext in _SHARED_EXTENSIONS:
      stale = os.path.join(native_lib_dir, f"{stem}{ext}")
      if os.path.exists(stale):
        os.remove(stale)

  core_dir = os.path.join(out_root, "client", "core", "flutter")
  found_src = ""
  found_name = ""
  for ext in _SHARED_EXTENSIONS:
    cand_name = f"{wanted_stem}{ext}"
    cand = os.path.join(core_dir, cand_name)
    if os.path.isfile(cand):
      found_src = cand
      found_name = cand_name
      break

  if not found_src:
    print(
        f"  ⚠️  Aether Flutter core library not built in {core_dir}"
        f" ({wanted_stem}[.so|.dylib|.dll]; run bin/aether build"
        " --platform=flutter)"
    )
    return False

  shutil.copyfile(found_src, os.path.join(native_lib_dir, found_name))
  mode_desc = (
      "scripting enabled" if scripting_enabled else "scripting disabled, no Boa"
  )
  print(f"  ✓ Staged Aether Flutter core library {found_name} ({mode_desc})")
  return True


# The OSes a Flutter app runs on natively, whose seed and tokens it ships.
FLUTTER_HOST_PLATFORMS = ("android", "ios", "macos")


def stage_flutter_assets(
    abs_app_dir: str, dest_flutter: str, dist_dir: str
) -> None:
  """Copies compiled Flutter `.pb` bundles, seed, tokens, and route manifests.

  Never writes any `.dart` or `pubspec.yaml` files into `dist_dir` (Decision 5).

  Args:
    abs_app_dir: Absolute path to the application directory.
    dest_flutter: Destination `<app>/flutter` package directory.
    dist_dir: Compiled `dist/` directory containing `.pb` bundles and routes.
  """
  del abs_app_dir
  assets_dir = os.path.join(dest_flutter, "assets")
  routes_assets_dir = os.path.join(assets_dir, "routes")
  seed_dir = os.path.join(assets_dir, "aether")
  bundles_dir = os.path.join(assets_dir, "_aether", "bundles")
  styles_dir = os.path.join(assets_dir, "_aether", "styles")

  if os.path.exists(routes_assets_dir):
    shutil.rmtree(routes_assets_dir)
  for d in (assets_dir, routes_assets_dir, seed_dir, bundles_dir, styles_dir):
    os.makedirs(d, exist_ok=True)

  routes_manifest: dict[str, str] = {}

  if os.path.isdir(dist_dir):
    dist_aether = os.path.join(dist_dir, "_aether")
    if os.path.isdir(dist_aether):
      dest_aether = os.path.join(assets_dir, "_aether")
      for root, _, files in os.walk(dist_aether):
        rel_path = os.path.relpath(root, dist_aether)
        target_dir = (
            os.path.join(dest_aether, rel_path)
            if rel_path != "."
            else dest_aether
        )
        os.makedirs(target_dir, exist_ok=True)
        for fname in sorted(files):
          if fname.endswith((".gz", ".br")) or any(
              tag in fname
              for tag in (".android.", ".ios.", ".web.", ".global.")
          ):
            continue
          if not fname.endswith((".pb", ".json")):
            continue
          shutil.copy2(
              os.path.join(root, fname), os.path.join(target_dir, fname)
          )

    # Flutter has no seed or tokens of its own: the app loads the seed (and,
    # without one, the tokens) of the OS it runs on (lib/aether_bundle.dart).
    for platform in FLUTTER_HOST_PLATFORMS:
      seed = os.path.join(
          dist_dir, "_aether", "bundles", f"aether_seed.{platform}.pb"
      )
      if os.path.isfile(seed):
        shutil.copy2(seed, os.path.join(seed_dir, f"seed.{platform}.pb"))
      tokens = os.path.join(
          dist_dir, "_aether", "styles", f"tokens.{platform}.latest.pb"
      )
      if os.path.isfile(tokens):
        shutil.copy2(
            tokens, os.path.join(styles_dir, f"tokens.{platform}.latest.pb")
        )

    for root, dirs, files in os.walk(dist_dir):
      dirs[:] = [
          d for d in dirs if d not in ("_aether", "native_views", "a2ui")
      ]
      rel_dir = os.path.relpath(root, dist_dir)
      for fname in sorted(files):
        if not fname.endswith(".pb") or fname.endswith(".gz"):
          continue
        rel_pb = (
            fname if rel_dir == "." else os.path.join(rel_dir, fname)
        ).replace(os.sep, "/")
        dst_pb = os.path.join(routes_assets_dir, *rel_pb.split("/"))
        os.makedirs(os.path.dirname(dst_pb), exist_ok=True)
        shutil.copy2(os.path.join(root, fname), dst_pb)
        route_key = "/" + rel_pb[: -len(".pb")]
        routes_manifest[route_key] = f"assets/routes/{rel_pb}"

    for root_pb in ("main.pb", "index.pb", "latest_eager.pb", "latest.pb"):
      cand_pb = os.path.join(dist_dir, root_pb)
      if os.path.isfile(cand_pb):
        shutil.copyfile(cand_pb, os.path.join(assets_dir, "main.pb"))
        break

  with open(
      os.path.join(assets_dir, "routes_manifest.json"),
      "w",
      encoding="utf-8",
  ) as f:
    json.dump({"routes": routes_manifest}, f, indent=2, sort_keys=True)
    f.write("\n")


def stage_flutter_app(
    abs_app_dir: str,
    dest_flutter: str,
    packages: list[Any],
    config: dict[str, Any],
    *,
    project_root: str,
    out_root: str,
    dist_dir: str,
    scripting_enabled: bool = True,
    mode: str = "production",
    clean: bool = False,
) -> None:
  """Copies `client/flutter/harness` to `dest_flutter` and hydrates all app artifacts."""
  template_flutter = os.path.join(project_root, "client", "flutter", "harness")
  if os.path.exists(dest_flutter) and clean:
    shutil.rmtree(dest_flutter)
  os.makedirs(dest_flutter, exist_ok=True)

  sdk_dir = os.path.join(project_root, "client", "flutter", "sdk")
  rel_sdk_path = os.path.relpath(sdk_dir, dest_flutter).replace(os.sep, "/")

  if os.path.isdir(template_flutter):
    for root, dirs, files in os.walk(template_flutter):
      dirs[:] = [d for d in dirs if d != "test"]
      rel = os.path.relpath(root, template_flutter)
      dest_d = dest_flutter if rel == "." else os.path.join(dest_flutter, rel)
      os.makedirs(dest_d, exist_ok=True)
      for fname in sorted(files):
        if fname == "BUILD":
          continue
        src_path = os.path.join(root, fname)
        dst_path = os.path.join(dest_d, fname)
        if fname.endswith((".dart", ".yaml")):
          with open(src_path, "r", encoding="utf-8") as sf:
            content = sf.read()
          if fname.endswith(".dart"):
            content = rewrite_sdk_imports_for_oss(content)
          elif fname == "pubspec.yaml":
            content = content.replace(
                "{{AETHER_FLUTTER_SDK_PATH}}", rel_sdk_path
            )
          with open(dst_path, "w", encoding="utf-8") as df:
            df.write(content)
        else:
          shutil.copyfile(src_path, dst_path)

  stage_flutter_network_config(
      abs_app_dir, project_root, dest_flutter, config, mode=mode
  )
  stage_flutter_native_views_and_registry(
      abs_app_dir,
      dest_flutter,
      packages,
      config,
      project_root=project_root,
  )
  stage_flutter_host_functions(abs_app_dir, dest_flutter)
  stage_flutter_core_library(dest_flutter, out_root, scripting_enabled)
  stage_flutter_assets(abs_app_dir, dest_flutter, dist_dir)
  stage_flutter_agent_tools(dest_flutter, dist_dir, project_root=project_root)

  staged_seeds = [
      p
      for p in FLUTTER_HOST_PLATFORMS
      if os.path.isfile(
          os.path.join(dest_flutter, "assets", "aether", f"seed.{p}.pb")
      )
  ]
  if not staged_seeds:
    print(
        f"  ⚠️  No native seeds in {dist_dir}; run"
        " `bin/aether build --platform=flutter` first."
    )
  print(
      "  ✓ Hydrated Flutter Client Package:"
      f" {os.path.relpath(dest_flutter, os.getcwd())}"
  )
