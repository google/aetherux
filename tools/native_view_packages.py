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
"""Native view packages: manifest loading, resolution, lockfile, client versions.

Specification: native_views/README.md. The build tools (scaffolder.py,
build_app.py) call `resolve_app_packages` once and drive Android, iOS and web
staging from the returned packages, so no tool scrapes source files for
registration functions (implicit legacy packages excepted, see
`infer_implicit_manifest`).
"""

from __future__ import annotations

import dataclasses
import glob
import hashlib
import json
import os
import posixpath
import re
import shutil
import subprocess
import sys
import tempfile
from typing import Any

MANIFEST_NAME = "aether_native_view.json"
LOCKFILE_NAME = "aether.lock.json"
CLIENT_VERSIONS_NAME = "client_versions.json"
# The native view runtime contract this SDK implements (README.md §6).
# Contract 4 is backwards-compatible with Contract 3 leaf packages (`^3`).
SDK_CONTRACT = 4
SUPPORTED_SDK_CONTRACTS = (3, 4)

# Props every native view takes from Aether itself, which a manifest can't
# declare: the per-instance fallback (README.md §6.3) and authored children
# (Contract 4, README.md §6.6).
RESERVED_PROP_NAMES = frozenset({"fallback", "children"})
PLATFORMS = ("android", "ios", "web")
ALL_PLATFORMS = (
    "android",
    "ios",
    "macos",
    "web",
    "flutter",
)
FIRST_PARTY_SCOPE = "@aether/"
RESERVED_SCOPES = ("@aether/", "@aetherux/")
LOCAL_PREFIX = "local/"
DEFAULT_CLIENT_VERSION = "v1"

_NAME_RE = re.compile(
    r"^(@[a-z0-9][a-z0-9._-]*/[a-z0-9][a-z0-9._-]*|local/[A-Za-z0-9_][A-Za-z0-9_.-]*)$"
)
_SEMVER_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")
_COMPONENT_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_.]*$")
_PROP_TYPES = frozenset([
    "string",
    "number",
    "integer",
    "boolean",
    "enum",
    "image",
    "list",
    "object",
    "any",
])
_TOP_LEVEL_KEYS = frozenset([
    "$schema",
    "name",
    "version",
    "contract",
    "component",
    "description",
    "props",
    "types",
    "events",
    "host_functions_namespace",
    "host_functions",
    "playback",
    "media",
    "children",
    "aot",
    "dialects",
    "android",
    "ios",
    "macos",
    "flutter",
    "web",
    "binaries",
    "capabilities",
    "security",
    "script_modules",
    "build",
    "asset_compilers",
    "gym",
    "module",
    "module_types",
])
_CAPABILITY_NAME_RE = re.compile(r"^[a-z][a-z0-9_]*$")
_HOST_FN_NS_RE = re.compile(r"^[a-z][A-Za-z0-9_]*$")
_HOST_FN_ID_RE = re.compile(r"^[a-z][A-Za-z0-9_]*\.[A-Za-z_][A-Za-z0-9_.]*$")
_HOST_FN_PARAM_RE = re.compile(r"^[A-Za-z_$][A-Za-z0-9_$]*$")
_HOST_FN_SYMBOL_RE = re.compile(
    r"^[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)*$"
)
_DART_IDENT_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
_DART_HOST_FN_SYMBOL_RE = re.compile(
    r"^(?:(?:package:)?[A-Za-z0-9_./-]+:)?[A-Za-z_][A-Za-z0-9_]*$"
)


def _is_valid_dart_host_fn_symbol(rhf: str) -> bool:
  if "\\" in rhf or not _DART_HOST_FN_SYMBOL_RE.fullmatch(rhf):
    return False
  if rhf.startswith("package:"):
    rest = rhf[len("package:") :]
    if ":" not in rest:
      return False
    pkg_path, fn_name = rest.rsplit(":", 1)
    parts = pkg_path.split("/")
    if (
        len(parts) < 2
        or pkg_path.startswith("/")
        or any(seg in ("", ".", "..") for seg in parts)
    ):
      return False
    return bool(_DART_IDENT_RE.fullmatch(fn_name))
  if ":" in rhf:
    rel_file, fn_name = rhf.rsplit(":", 1)
    if (
        not rel_file
        or rel_file.startswith("/")
        or "//" in rel_file
        or ".." in rel_file.split("/")
    ):
      return False
    norm = posixpath.normpath(rel_file)
    if norm in ("", ".", "..") or norm.startswith(("../", "/")):
      return False
    return bool(_DART_IDENT_RE.fullmatch(fn_name))
  return bool(_DART_IDENT_RE.fullmatch(rhf))
_HOST_FN_KEYS = frozenset(
    ["description", "capability", "allowUntrusted", "platforms", "params", "returns"]
)
_MAX_HOST_FN_ID_BYTES = 256
_CAPABILITY_KEYS = frozenset(["props", "events", "schemes", "doc"])
_SECURITY_KEYS = frozenset(["untrusted_routes", "untrusted", "network"])
_SCHEME_RE = re.compile(r"^[a-z][a-z0-9+.-]*$")
# Capabilities whose untrusted grant beyond the package default requires an
# explicit origin allowlist (`"origins": ["https://...", ...]`).
ORIGIN_REQUIRED_CAPABILITIES = frozenset(["camera", "microphone", "network"])
# Platforms whose clients run `script_modules` in the core's Boa. The web runs
# package JavaScript in the browser and never stages them.
SCRIPT_MODULE_PLATFORMS = ("android", "ios", "macos", "flutter")
_SCRIPT_MODULE_KEYS = frozenset(
    ["name", "sources", "chunks", "limits", "kernel_extensions", "platforms"]
)
# `asset_compilers` (README.md §8.6): where a compiler's output is cached in the
# app, and the folder it is staged under in an app's assets or resources.
ASSET_CACHE_DIR = os.path.join(".aether", "assets")
APP_ASSETS_DIR = "aether_native_views"
WEB_APP_ASSETS_DIR = "app"
_ASSET_COMPILER_KEYS = frozenset(["match", "command", "inputs", "exclude"])
_MODULE_NAME_RE = re.compile(r"^[A-Za-z0-9@/._:-]{1,128}$")
_CHUNK_ID_RE = re.compile(r"^[a-z0-9][a-z0-9_-]{0,63}$")
SCRIPT_MODULES_INDEX = "aether_script_modules.json"
SCRIPT_MODULES_DIR = "aether_script_modules"
_PLATFORM_KEYS = {
    "android": frozenset([
        "sources",
        "register",
        "register_host_functions",
        "bazel_deps",
        "maven",
        "maven_repositories",
        "maven_local",
        "jni_libs",
        "permissions",
    ]),
    "ios": frozenset([
        "sources",
        "register",
        "register_host_functions",
        "bazel_deps",
        "spm",
        "frameworks",
    ]),
    "macos": frozenset([
        "sources",
        "register",
        "register_host_functions",
        "bazel_deps",
        "spm",
        "frameworks",
    ]),
    "flutter": frozenset(
        ["sources", "register", "register_host_functions", "pubspec_deps"]
    ),
    "web": frozenset([
        "entry",
        "host_functions",
        "assets",
        "vendor",
        "imports",
        "csp",
        "preload",
        "plugins",
    ]),
}
_LEGACY_WEB_ENTRIES = ("web.mjs", "web.js", "web.html")
# Paths never hashed or copied from a package directory.
_IGNORED_DIRS = frozenset(
    ["node_modules", ".git", "__pycache__", "dist", "build"]
)


def expand_env_path(value: str) -> str | None:
  """`${NAME}` -> the environment variable's value ("" when unset); None for other values.

  Lets a manifest point at a path only the developer's environment knows (a
  local checkout of a package's engine, say) without hardcoding it.
  """
  m = re.fullmatch(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}", value.strip())
  if not m:
    return None
  return os.environ.get(m.group(1), "")


def vendor_overrides() -> dict[str, dict[str, str]]:
  """Build-provided `web.vendor` files: package name -> staged path -> file.

  Read from the JSON file `$AETHER_NATIVE_VIEW_VENDOR` names (written by
  `aether_app_dist` from the packages' Bazel `web_vendor` targets, or passed to
  `build_app.py --native-view-vendor`). These come before a manifest's
  candidate paths, so a build supplies a package's third-party files without
  the manifest naming where they live.

  Returns:
    The map, or {} when the variable is unset or the file is unreadable.
  """
  path = os.environ.get("AETHER_NATIVE_VIEW_VENDOR", "")
  if not path or not os.path.isfile(path):
    return {}
  try:
    with open(path, encoding="utf-8") as f:
      data = json.load(f)
  except (OSError, ValueError):
    return {}
  if not isinstance(data, dict):
    return {}
  return {
      pkg: {k: v for k, v in files.items() if isinstance(v, str)}
      for pkg, files in data.items()
      if isinstance(files, dict)
  }


class PackageError(Exception):
  """A package can't be resolved, validated or reconciled with client versions."""


def configured_platforms(config: dict[str, Any] | None) -> tuple[str, ...]:
  """Active target platforms for an app (`PLATFORMS` unless `config["platforms"]` is set)."""
  if not isinstance(config, dict):
    return PLATFORMS
  raw = config.get("platforms")
  if not isinstance(raw, list) or not raw:
    return PLATFORMS
  deduped: list[str] = []
  for item in raw:
    if not isinstance(item, str) or item not in ALL_PLATFORMS:
      raise PackageError(
          f"aether_app_config.json: unknown platform {item!r} in 'platforms'"
          f" (expected subset of {', '.join(ALL_PLATFORMS)})"
      )
    if item not in deduped:
      deduped.append(item)
  return tuple(deduped)


@dataclasses.dataclass(frozen=True)
class AppAssets:
  """The cached output of one asset compiler (README.md §8.6)."""

  root: str
  exclude: dict[str, list[str]]

  def files(self, platform: str) -> list[tuple[str, str]]:
    """`(path, path relative to the output)` of each file `platform` gets."""
    patterns = self.exclude.get(platform)
    if patterns is None and platform == "macos":
      patterns = self.exclude.get("ios")
    dropped = set(_expand_globs(self.root, patterns or []))
    return [
        (path, os.path.relpath(path, self.root).replace(os.sep, "/"))
        for path in _walk_files(self.root)
        if path not in dropped
    ]


@dataclasses.dataclass(frozen=True)
class Package:
  """A resolved native view package."""

  name: str
  version: str
  component: str
  root: str
  manifest: dict[str, Any]
  source: dict[str, Any]
  implicit: bool = False
  untrusted_allow: tuple[str, ...] = ()
  untrusted_origins: tuple[str, ...] = ()
  untrusted_blocked: bool = True
  has_policy_override: bool = False
  client_runtime: str = "enabled"
  # What the package's `asset_compilers` wrote for the app
  # (`run_asset_compilers`), one entry per compiler that ran.
  app_assets: tuple["AppAssets", ...] = ()

  @property
  def major(self) -> int:
    return parse_semver(self.version)[0]

  def declared_capabilities(self) -> tuple[str, ...]:
    caps = self.manifest.get("capabilities")
    if not isinstance(caps, dict):
      return ()
    return tuple(sorted(caps.keys()))

  def network_schemes(self) -> tuple[str, ...]:
    caps = self.manifest.get("capabilities") or {}
    net_cap = caps.get("network") if isinstance(caps, dict) else None
    if isinstance(net_cap, dict) and isinstance(net_cap.get("schemes"), list):
      schemes = [str(s).lower() for s in net_cap["schemes"] if s]
      if schemes:
        return tuple(dict.fromkeys(schemes))
    sec = self.manifest.get("security") or {}
    if isinstance(sec, dict) and isinstance(sec.get("network"), list):
      schemes = [str(s).lower() for s in sec["network"] if s]
      if schemes:
        return tuple(dict.fromkeys(schemes))
    return ("https",)

  def has_capability_policy(self) -> bool:
    return bool(self.declared_capabilities()) or self.has_policy_override

  def policy_metadata(self) -> dict[str, Any]:
    caps = self.manifest.get("capabilities")
    return {
        "capabilities": caps if isinstance(caps, dict) else {},
        "untrusted_allow": list(self.untrusted_allow),
        "untrusted_origins": list(self.untrusted_origins),
        "network_schemes": list(self.network_schemes()),
        "untrusted_blocked": self.untrusted_blocked,
    }

  def platform_block(self, platform: str) -> dict[str, Any]:
    block = self.manifest.get(platform)
    if isinstance(block, dict):
      return block
    if platform == "macos":
      ios_block = self.manifest.get("ios")
      if isinstance(ios_block, dict):
        return ios_block
    return {}

  def implements(self, platform: str) -> bool:
    if isinstance(self.manifest.get(platform), dict):
      return True
    if platform == "macos":
      return isinstance(self.manifest.get("ios"), dict)
    return False

  def platforms(self) -> list[str]:
    return [p for p in ALL_PLATFORMS if isinstance(self.manifest.get(p), dict)]

  def sources(self, platform: str) -> list[str]:
    """Absolute, sorted source files for `platform` (android / ios / macos / flutter)."""
    block = self.platform_block(platform)
    return _expand_globs(self.root, block.get("sources", []))

  def register_symbol(self, platform: str) -> str:
    return self.platform_block(platform).get("register", "")

  def register_host_functions_symbol(self, platform: str) -> str:
    return self.platform_block(platform).get("register_host_functions", "")

  def host_functions(self) -> dict[str, dict[str, Any]]:
    raw = self.manifest.get("host_functions")
    return dict(raw) if isinstance(raw, dict) else {}

  def web_entry(self) -> str | None:
    block = self.manifest.get("web") or {}
    entry = block.get("entry")
    return os.path.join(self.root, entry) if entry else None

  def web_host_functions(self) -> str | None:
    block = self.manifest.get("web") or {}
    rel = block.get("host_functions")
    return os.path.join(self.root, rel) if isinstance(rel, str) and rel else None

  def web_plugins(self) -> list[str]:
    """Plugins of Aether's web runtime that the package needs."""
    block = self.manifest.get("web") or {}
    return list(block.get("plugins") or [])

  def web_assets(self) -> list[str]:
    block = self.manifest.get("web") or {}
    return _expand_globs(self.root, block.get("assets", []))

  def web_vendor(
      self, search_roots: list[str]
  ) -> tuple[list[tuple[str, str]], list[str]]:
    """Resolves `web.vendor`: third-party files the package stages but doesn't ship.

    Each staged path lists candidate sources, tried in order under every root
    in `search_roots` (the workspace for vendored files, the app and project
    for `node_modules/...`). Returns `([(source, staged_rel)], [missing
    staged_rel])`.
    """
    block = self.manifest.get("web") or {}
    found: list[tuple[str, str]] = []
    missing: list[str] = []
    built = vendor_overrides().get(self.name, {})
    for staged, candidates in sorted((block.get("vendor") or {}).items()):
      hit = built.get(staged) if os.path.isfile(built.get(staged, "")) else None
      for cand in [] if hit else candidates:
        env_path = expand_env_path(cand)
        if env_path is not None:
          if env_path and os.path.isfile(env_path):
            hit = env_path
            break
          continue
        for root in [self.root, *search_roots]:
          path = os.path.join(root, cand)
          if os.path.isfile(path):
            hit = path
            break
        if hit:
          break
      if not hit:
        local_staged = os.path.join(self.root, staged)
        if os.path.isfile(local_staged):
          hit = local_staged
      if hit:
        found.append((hit, staged))
      else:
        missing.append(staged)
    return found, missing

  def _find_file(self, candidates: list[str], search_roots: list[str]) -> str:
    """Finds the first existing candidate file path.

    Checks `$AETHER_NATIVE_VIEW_VENDOR` overrides, `${VAR}` paths,
    package-relative paths, and paths under each search root in order.

    Returns:
      The resolved file path, or '' when no candidate exists.
    """
    built = vendor_overrides().get(self.name, {})
    for cand in candidates:
      override = built.get(cand) or built.get(os.path.basename(cand))
      if override and os.path.isfile(override):
        return override
      env_path = expand_env_path(cand)
      if env_path is not None:
        if env_path and os.path.isfile(env_path):
          return env_path
        continue
      for root in [self.root, *search_roots]:
        path = os.path.join(root, cand)
        if os.path.isfile(path):
          return path
    return ""

  def script_modules(
      self, platform: str, search_roots: list[str] | None = None
  ) -> list[dict[str, Any]]:
    """Resolves the package's `script_modules` for `platform`.

    Each result is `{"name", "sources": [abs paths], "limits": dict | None,
    "kernel_extensions": [...]}`. Raises PackageError for a missing source or
    an unreadable limits file.
    """
    roots = search_roots or []
    out: list[dict[str, Any]] = []
    for m in self.manifest.get("script_modules") or []:
      if platform not in m.get("platforms", SCRIPT_MODULE_PLATFORMS):
        continue
      name = script_module_name(self.manifest, m)
      sources = []
      for spec in m["sources"]:
        candidates = [spec] if isinstance(spec, str) else spec
        hit = self._find_file(candidates, roots)
        if not hit:
          raise PackageError(
              f"{self.name}: script module '{name}' source not found:"
              f" {candidates}"
          )
        sources.append(hit)
      chunks: dict[str, list[str]] = {}
      for chunk_id, chunk_specs in sorted((m.get("chunks") or {}).items()):
        resolved_chunk = []
        for spec in chunk_specs:
          candidates = [spec] if isinstance(spec, str) else spec
          hit = self._find_file(candidates, roots)
          if not hit:
            raise PackageError(
                f"{self.name}: script module '{name}' chunk '{chunk_id}'"
                f" source not found: {candidates}"
            )
          resolved_chunk.append(hit)
        chunks[chunk_id] = resolved_chunk
      limits = m.get("limits")
      if isinstance(limits, str):
        path = self._find_file([limits], roots)
        if not path:
          raise PackageError(
              f"{self.name}: script module '{name}' limits not found: {limits}"
          )
        try:
          with open(path, "r", encoding="utf-8") as f:
            limits = json.load(f)
        except (OSError, ValueError) as e:
          raise PackageError(f"{path}: {e}") from e
        if not isinstance(limits, dict):
          raise PackageError(f"{path}: limits must be a JSON object")
      out.append({
          "name": name,
          "sources": sources,
          "chunks": chunks,
          "limits": limits,
          "kernel_extensions": list(m.get("kernel_extensions", [])),
      })
    return out


# ---------------------------------------------------------------------------
# Semver
# ---------------------------------------------------------------------------


def parse_semver(version: str) -> tuple[int, int, int]:
  m = _SEMVER_RE.match(version.strip())
  if not m:
    raise PackageError(
        f"invalid version '{version}' (expected MAJOR.MINOR.PATCH)"
    )
  return int(m.group(1)), int(m.group(2)), int(m.group(3))


def _parse_partial(text: str) -> tuple[int, ...]:
  parts = text.strip().split(".")
  if not parts or len(parts) > 3 or not all(p.isdigit() for p in parts):
    raise PackageError(f"invalid version range component '{text}'")
  return tuple(int(p) for p in parts)


def _pad(v: tuple[int, ...]) -> tuple[int, int, int]:
  padded = list(v) + [0] * (3 - len(v))
  return padded[0], padded[1], padded[2]


def satisfies(version: str | int, spec: str) -> bool:
  """Whether `version` satisfies the range `spec` (README.md §3).

  `version` may be a full semver string or a bare integer (a contract
  version, treated as `N.0.0`).
  """
  v = (version, 0, 0) if isinstance(version, int) else parse_semver(version)
  spec = spec.strip()
  if spec in ("", "*"):
    return True
  for comparator in spec.split():
    if not _satisfies_one(v, comparator):
      return False
  return True


def _satisfies_one(v: tuple[int, int, int], comp: str) -> bool:
  if comp.startswith("^"):
    base = _parse_partial(comp[1:])
    lo = _pad(base)
    if lo[0] > 0 or len(base) == 1:
      hi = (lo[0] + 1, 0, 0)
    elif lo[1] > 0 or len(base) == 2:
      hi = (0, lo[1] + 1, 0)
    else:
      hi = (0, 0, lo[2] + 1)
    return lo <= v < hi
  if comp.startswith("~"):
    base = _parse_partial(comp[1:])
    lo = _pad(base)
    hi = (lo[0] + 1, 0, 0) if len(base) == 1 else (lo[0], lo[1] + 1, 0)
    return lo <= v < hi
  for op in (">=", "<=", ">", "<", "="):
    if comp.startswith(op):
      target = _pad(_parse_partial(comp[len(op) :]))
      return {
          ">=": v >= target,
          "<=": v <= target,
          ">": v > target,
          "<": v < target,
          "=": v == target,
      }[op]
  base = _parse_partial(comp)
  if len(base) == 3:
    return v == base
  # A partial version ("1" or "1.2") matches anything with that prefix.
  return v[: len(base)] == base


def contract_supported(spec: str) -> bool:
  """Whether this SDK supports a manifest's `contract` range."""
  return any(satisfies(c, spec) for c in SUPPORTED_SDK_CONTRACTS)


# ---------------------------------------------------------------------------
# Manifests
# ---------------------------------------------------------------------------


def validate_manifest(manifest: Any, where: str = "manifest") -> list[str]:
  """Returns a list of human-readable problems (empty when valid)."""
  errors: list[str] = []
  if not isinstance(manifest, dict):
    return [f"{where}: must be a JSON object"]

  for key in manifest:
    if key not in _TOP_LEVEL_KEYS:
      errors.append(f"{where}: unknown field '{key}'")

  name = manifest.get("name")
  if not isinstance(name, str) or not _NAME_RE.match(name):
    errors.append(
        f"{where}: 'name' must be '@scope/name' or 'local/<Folder>' (got"
        f" {name!r})"
    )
  version = manifest.get("version")
  if not isinstance(version, str) or not _SEMVER_RE.match(version):
    errors.append(
        f"{where}: 'version' must be MAJOR.MINOR.PATCH (got {version!r})"
    )
  contract = manifest.get("contract")
  if not isinstance(contract, str):
    errors.append(
        f"{where}: 'contract' must be a version range string, e.g. \"^3\""
    )
  else:
    try:
      satisfies(SDK_CONTRACT, contract)
    except PackageError as e:
      errors.append(f"{where}: 'contract': {e}")
  component = manifest.get("component")
  if not isinstance(component, str) or not _COMPONENT_RE.match(component):
    errors.append(
        f"{where}: 'component' must be an identifier (got {component!r})"
    )

  types = manifest.get("types", {})
  if not isinstance(types, dict):
    errors.append(f"{where}: 'types' must be an object")
    types = {}
  for type_name, fields in types.items():
    if not isinstance(fields, dict):
      errors.append(f"{where}: types.{type_name} must be an object")
      continue
    for field, spec in fields.items():
      errors.extend(
          _validate_prop(spec, f"{where}: types.{type_name}.{field}", types)
      )

  props = manifest.get("props", {})
  if not isinstance(props, dict):
    errors.append(f"{where}: 'props' must be an object")
  else:
    for prop, spec in props.items():
      if prop in RESERVED_PROP_NAMES:
        if prop == "children":
          errors.append(
              f"{where}: props.children is reserved: authored children are"
              " controlled by top-level 'children: true' (contract 4,"
              " README.md §6.6)"
          )
        else:
          errors.append(
              f"{where}: props.{prop} is reserved: every native view takes"
              f" '{prop}' (the per-instance fallback, README.md §6.3)"
          )
        continue
      errors.extend(_validate_prop(spec, f"{where}: props.{prop}", types))

  events = manifest.get("events", {})
  if not isinstance(events, dict) or not all(
      isinstance(v, dict) for v in events.values()
  ):
    errors.append(
        f"{where}: 'events' must map trigger names to payload objects"
    )

  if "playback" in manifest and not isinstance(manifest["playback"], bool):
    errors.append(f"{where}: 'playback' must be a boolean")
  if "media" in manifest and not isinstance(manifest["media"], bool):
    errors.append(f"{where}: 'media' must be a boolean")
  if "children" in manifest and not isinstance(manifest["children"], bool):
    errors.append(f"{where}: 'children' must be a boolean")
  elif manifest.get("children") is True and isinstance(contract, str):
    try:
      if satisfies(3, contract) or not satisfies(4, contract):
        errors.append(
            f"{where}: 'children: true' requires native view contract 4"
            " (set \"contract\": \"^4\")"
        )
    except PackageError:
      pass
  if "aot" in manifest:
    errors.extend(_validate_aot(manifest["aot"], where))
  if "dialects" in manifest:
    errors.extend(_validate_dialects(manifest["dialects"], where))

  for platform in ALL_PLATFORMS:
    if platform not in manifest:
      continue
    block = manifest[platform]
    if not isinstance(block, dict):
      errors.append(f"{where}: '{platform}' must be an object")
      continue
    for key in block:
      if key not in _PLATFORM_KEYS[platform]:
        errors.append(f"{where}: unknown field '{platform}.{key}'")
    if platform == "web":
      entry = block.get("entry")
      if not isinstance(entry, str) or not entry:
        errors.append(f"{where}: 'web.entry' is required")
      elif not _is_valid_relative_subpath(entry):
        errors.append(
            f"{where}: 'web.entry' must be a relative path inside the package"
        )
      if "host_functions" in block:
        whf = block["host_functions"]
        if not _is_valid_relative_subpath(whf):
          errors.append(
              f"{where}: 'web.host_functions' must be a relative path inside"
              " the package"
          )
      if "assets" in block:
        assets = block["assets"]
        if not isinstance(assets, list) or not all(
            _is_valid_relative_subpath(a) for a in assets
        ):
          errors.append(
              f"{where}: 'web.assets' must be a list of relative paths or"
              " globs inside the package"
          )
      vendor = block.get("vendor", {})
      if not isinstance(vendor, dict) or not all(
          _is_valid_relative_subpath(k)
          and isinstance(v, list)
          and v
          and all(isinstance(c, str) for c in v)
          for k, v in vendor.items()
      ):
        errors.append(
            f"{where}: 'web.vendor' must map a staged path inside the package"
            " to a list of candidate source paths"
        )
      preload = block.get("preload", "auto")
      if preload not in ("auto", "eager", "never"):
        errors.append(f"{where}: 'web.preload' must be auto, eager or never")
      plugins = block.get("plugins", [])
      if not isinstance(plugins, list) or not all(
          isinstance(p, str) and p for p in plugins
      ):
        errors.append(f"{where}: 'web.plugins' must be a list of plugin names")
    else:
      sources = block.get("sources")
      if (
          not isinstance(sources, list)
          or not sources
          or not all(isinstance(s, str) for s in sources)
      ):
        errors.append(
            f"{where}: '{platform}.sources' must be a non-empty list of globs"
        )
      if not isinstance(block.get("register"), str) or not block.get(
          "register"
      ):
        errors.append(f"{where}: '{platform}.register' is required")
      if "register_host_functions" in block:
        rhf = block["register_host_functions"]
        if platform == "flutter":
          valid_rhf = isinstance(rhf, str) and bool(rhf) and _is_valid_dart_host_fn_symbol(rhf)
        else:
          valid_rhf = isinstance(rhf, str) and bool(rhf) and bool(_HOST_FN_SYMBOL_RE.fullmatch(rhf))
        if not valid_rhf:
          errors.append(
              f"{where}: '{platform}.register_host_functions' must be a valid"
              " symbol name"
          )
      if platform == "android" and "maven_local" in block:
        local = block["maven_local"]
        projects = local.get("projects") if isinstance(local, dict) else None
        if (
            not isinstance(local, dict)
            or not isinstance(local.get("local_path_env"), str)
            or not local.get("local_path_env")
            or not isinstance(projects, dict)
            or not all(
                isinstance(k, str) and isinstance(v, str) and k and v
                for k, v in projects.items()
            )
        ):
          errors.append(
              f"{where}: 'android.maven_local' must be {{\"local_path_env\":"
              ' VAR, "projects": {"group:artifact": dir}}'
          )
      if platform == "flutter" and "pubspec_deps" in block:
        pdeps = block["pubspec_deps"]
        if not isinstance(pdeps, dict) or not all(
            isinstance(k, str) and bool(k) and isinstance(v, (str, dict))
            for k, v in pdeps.items()
        ):
          errors.append(
              f"{where}: 'flutter.pubspec_deps' must map package names to"
              " version strings or dependency specs"
          )

  binaries = manifest.get("binaries", [])
  if not isinstance(binaries, list):
    errors.append(f"{where}: 'binaries' must be a list")
  else:
    for i, b in enumerate(binaries):
      if not (
          isinstance(b, dict)
          and isinstance(b.get("path"), str)
          and isinstance(b.get("sha256"), str)
          and re.fullmatch(r"[0-9a-f]{64}", b["sha256"])
      ):
        errors.append(
            f"{where}: binaries[{i}] needs 'path' and a lowercase hex 'sha256'"
        )

  errors.extend(_validate_script_modules(manifest, where))
  errors.extend(_validate_build(manifest.get("build"), where))
  errors.extend(_validate_asset_compilers(manifest, where))
  errors.extend(_validate_gym(manifest, where))
  errors.extend(_validate_module(manifest, where))
  errors.extend(_validate_capabilities_and_security(manifest, where))
  errors.extend(_validate_host_functions(manifest, where))

  return errors


def _validate_gym(manifest: dict[str, Any], where: str) -> list[str]:
  """Problems in a manifest's `gym` (README.md §8.7)."""
  if "gym" not in manifest:
    return []
  gym = manifest["gym"]
  if (
      not isinstance(gym, dict)
      or not _is_string_list(gym.get("command"))
      or not gym["command"]
      or not set(gym) <= {"command", "description"}
      or not isinstance(gym.get("description", ""), str)
  ):
    return [
        f"{where}: 'gym' must be {{\"command\": [argv...], \"description\"?: text}}"
    ]
  return []


def _validate_asset_compilers(
    manifest: dict[str, Any], where: str
) -> list[str]:
  """Problems in a manifest's `asset_compilers` (README.md §8.6)."""
  if "asset_compilers" not in manifest:
    return []
  compilers = manifest["asset_compilers"]
  if not isinstance(compilers, list) or not compilers:
    return [f"{where}: 'asset_compilers' must be a non-empty list"]

  def bad_globs(value: Any) -> bool:
    return not isinstance(value, list) or not all(
        _is_valid_relative_subpath(v) for v in value
    )

  errors: list[str] = []
  for i, compiler in enumerate(compilers):
    at = f"{where}: asset_compilers[{i}]"
    if not isinstance(compiler, dict):
      errors.append(f"{at} must be an object")
      continue
    for key in compiler:
      if key not in _ASSET_COMPILER_KEYS:
        errors.append(f"{at}: unknown field '{key}'")
    if bad_globs(compiler.get("match")) or not compiler.get("match"):
      errors.append(
          f"{at}: 'match' must be a non-empty list of globs inside the app,"
          ' e.g. ["src/game/**/*.ts"]'
      )
    command = compiler.get("command")
    if not _is_string_list(command) or not command or not all(command):
      errors.append(
          f"{at}: 'command' must be a non-empty list of strings (an argv, no"
          " shell)"
      )
    if bad_globs(compiler.get("inputs", [])):
      errors.append(f"{at}: 'inputs' must be a list of globs in the package")
    exclude = compiler.get("exclude", {})
    if not isinstance(exclude, dict):
      errors.append(f"{at}: 'exclude' must map platforms to lists of globs")
      continue
    for platform, globs in exclude.items():
      if platform not in ALL_PLATFORMS:
        errors.append(
            f"{at}: unknown platform 'exclude.{platform}' (expected one of"
            f" {', '.join(ALL_PLATFORMS)})"
        )
      elif bad_globs(globs):
        errors.append(
            f"{at}: 'exclude.{platform}' must be a list of globs in the"
            " command's output"
        )
  return errors


def _validate_module(manifest: dict[str, Any], where: str) -> list[str]:
  """Problems in a manifest's `module` and `module_types` (README.md §8.5)."""
  errors: list[str] = []
  for key, suffixes, example in (
      ("module", (".ts", ".tsx"), "kit.tsx"),
      ("module_types", (".d.ts",), "kit.d.ts"),
  ):
    if key not in manifest:
      continue
    value = manifest[key]
    if (
        not isinstance(value, str)
        or not _is_valid_relative_subpath(value)
        or not value.endswith(suffixes)
        or (key == "module" and value.endswith(".d.ts"))
    ):
      errors.append(
          f"{where}: '{key}' must be a {' or '.join(suffixes)} file in the"
          f" package, e.g. \"{example}\" (got {value!r})"
      )
  if ("module" in manifest) != ("module_types" in manifest):
    errors.append(
        f"{where}: 'module' and 'module_types' go together: the module's code"
        " and the declarations TypeScript checks imports against"
    )
  if (
      "module" in manifest
      and str(manifest.get("name")).startswith("@aether/")
      and "/" in str(manifest["module"])
  ):
    errors.append(
        f"{where}: a first-party 'module' must be at the top of the package"
        " folder, where the compiler embeds it from"
    )
  return errors


def _package_file(pkg: Package, key: str) -> str | None:
  """The path of the file manifest field `key` names, inside the package."""
  rel = pkg.manifest.get(key)
  if not rel:
    return None
  return os.path.join(pkg.root, rel)


def _module_types_lines(pkg: Package, indent: str) -> list[str]:
  """The package's `module_types` file as the body of a module declaration.

  The file's header comment is dropped, and so is `declare`, which TypeScript
  refuses inside `declare module`.
  """
  path = _package_file(pkg, "module_types")
  if not path:
    return []
  with open(path, "r", encoding="utf-8") as f:
    text = f.read()
  text = re.sub(r"\A\s*(?://[^\n]*\n\s*)+", "", text)
  text = re.sub(r"(?m)^(\s*export\s+)declare\s+", r"\1", text)
  text = re.sub(r"(?m)^declare\s+", "", text)
  return [(indent + line).rstrip() for line in text.strip().splitlines()]


def default_host_functions_namespace(package_name: str) -> str:
  """Derives default camelCase namespace from `@scope/name` or `local/Name`."""
  leaf = package_name.rsplit("/", 1)[-1] if "/" in package_name else package_name
  parts = [p for p in re.split(r"[^A-Za-z0-9]+", leaf) if p]
  if not parts:
    return ""
  first = parts[0]
  head = first[0].lower() + first[1:]
  tail = "".join(p[0].upper() + p[1:] for p in parts[1:])
  return head + tail


def host_functions_namespace(manifest: dict[str, Any]) -> str:
  """Returns the declared or derived namespace for `manifest`'s host_functions."""
  explicit = manifest.get("host_functions_namespace")
  if isinstance(explicit, str) and explicit:
    return explicit
  name = manifest.get("name")
  return default_host_functions_namespace(name) if isinstance(name, str) else ""


def _validate_host_functions(manifest: dict[str, Any], where: str) -> list[str]:
  """Validates `host_functions_namespace` and `host_functions` entries."""
  errors: list[str] = []
  explicit_ns = manifest.get("host_functions_namespace")
  if explicit_ns is not None:
    if not isinstance(explicit_ns, str) or not _HOST_FN_NS_RE.fullmatch(explicit_ns):
      errors.append(
          f"{where}: 'host_functions_namespace' must match ^[a-z][A-Za-z0-9_]*$"
      )
    elif explicit_ns.lower() == "aether":
      errors.append(
          f"{where}: 'host_functions_namespace' cannot be reserved 'aether'"
      )

  raw = manifest.get("host_functions")
  if raw is None:
    return errors
  if not isinstance(raw, dict):
    errors.append(f"{where}: 'host_functions' must be an object")
    return errors

  ns = host_functions_namespace(manifest)
  if not ns or not _HOST_FN_NS_RE.fullmatch(ns):
    errors.append(
        f"{where}: cannot derive a valid host_functions namespace from"
        f" {manifest.get('name')!r}; set 'host_functions_namespace'"
    )
    ns = ""
  elif ns.lower() == "aether":
    errors.append(
        f"{where}: host_functions namespace 'aether' is reserved; set"
        " 'host_functions_namespace'"
    )
    ns = ""

  caps = manifest.get("capabilities")
  declared_caps = set(caps.keys()) if isinstance(caps, dict) else set()

  for fn_id, spec in raw.items():
    at = f"{where}: host_functions.{fn_id}"
    if not isinstance(fn_id, str) or not fn_id:
      errors.append(f"{where}: host_functions keys must be non-empty strings")
      continue
    if len(fn_id.encode("utf-8")) > _MAX_HOST_FN_ID_BYTES:
      errors.append(
          f"{at}: function id exceeds {_MAX_HOST_FN_ID_BYTES} UTF-8 bytes"
      )
    if fn_id.lower().startswith("aether."):
      errors.append(f"{at}: 'aether.*' prefix is reserved for Aether itself")
    elif (
        not _HOST_FN_ID_RE.fullmatch(fn_id)
        or ".." in fn_id
        or fn_id.endswith(".")
    ):
      errors.append(
          f"{at}: invalid host function id (expected '<namespace>.<name>')"
      )
    elif ns and not fn_id.startswith(f"{ns}."):
      errors.append(
          f"{at}: host function id must start with package namespace '{ns}.'"
      )

    if not isinstance(spec, dict):
      errors.append(f"{at}: must be an object")
      continue
    for k in spec:
      if k not in _HOST_FN_KEYS:
        errors.append(f"{at}: unknown field '{k}'")
    if "description" in spec and not isinstance(spec["description"], str):
      errors.append(f"{at}.description: must be a string")
    if "allowUntrusted" in spec and not isinstance(spec["allowUntrusted"], bool):
      errors.append(f"{at}.allowUntrusted: must be a boolean")
    if "capability" in spec:
      cap = spec["capability"]
      if not isinstance(cap, str) or not _CAPABILITY_NAME_RE.fullmatch(cap):
        errors.append(f"{at}.capability: must match ^[a-z][a-z0-9_]*$")
      elif cap not in declared_caps:
        errors.append(
            f"{at}.capability: '{cap}' is not declared in manifest 'capabilities'"
        )
    if "platforms" in spec:
      plats = spec["platforms"]
      if (
          not isinstance(plats, list)
          or not plats
          or any(not isinstance(p, str) or p not in ALL_PLATFORMS for p in plats)
      ):
        errors.append(
            f"{at}.platforms: must be a non-empty subset of"
            f" {list(ALL_PLATFORMS)}"
        )
      elif len(set(plats)) != len(plats):
        errors.append(f"{at}.platforms: duplicate platform entries")
    if "params" in spec:
      params = spec["params"]
      if not isinstance(params, dict):
        errors.append(f"{at}.params: must be an object")
      else:
        for pk, pv in params.items():
          if not isinstance(pk, str) or not _HOST_FN_PARAM_RE.fullmatch(pk):
            errors.append(f"{at}.params: invalid parameter name {pk!r}")
          elif not isinstance(pv, (str, dict)):
            errors.append(
                f"{at}.params.{pk}: must be a type string or schema object"
            )
    if "returns" in spec and not isinstance(spec["returns"], (str, dict)):
      errors.append(f"{at}.returns: must be a type string or schema object")
  return errors


def _validate_capabilities_and_security(
    manifest: dict[str, Any], where: str
) -> list[str]:
  """Validates `capabilities` and `security` blocks in a package manifest."""
  errors: list[str] = []
  props = (
      manifest.get("props") if isinstance(manifest.get("props"), dict) else {}
  )
  events = (
      manifest.get("events") if isinstance(manifest.get("events"), dict) else {}
  )

  capabilities = manifest.get("capabilities")
  declared_caps: set[str] = set()
  if capabilities is not None:
    if not isinstance(capabilities, dict):
      errors.append(f"{where}: 'capabilities' must be an object")
    else:
      for cap_name, spec in capabilities.items():
        if not isinstance(cap_name, str) or not _CAPABILITY_NAME_RE.match(
            cap_name
        ):
          errors.append(
              f"{where}: capability name {cap_name!r} must match"
              " ^[a-z][a-z0-9_]*$"
          )
          continue
        declared_caps.add(cap_name)
        at = f"{where}: capabilities.{cap_name}"
        if not isinstance(spec, dict):
          errors.append(f"{at} must be an object")
          continue
        for k in spec:
          if k not in _CAPABILITY_KEYS:
            errors.append(f"{at}: unknown field '{k}'")
        if "doc" in spec and not isinstance(spec["doc"], str):
          errors.append(f"{at}.doc: must be a string")
        if "props" in spec:
          cprops = spec["props"]
          if not isinstance(cprops, list) or not all(
              isinstance(p, str) and p for p in cprops
          ):
            errors.append(f"{at}.props: must be a list of prop names")
          else:
            for p in cprops:
              if p not in props:
                errors.append(
                    f"{at}.props: '{p}' is not declared in manifest 'props'"
                )
        if "events" in spec:
          cevents = spec["events"]
          if not isinstance(cevents, list) or not all(
              isinstance(e, str) and e for e in cevents
          ):
            errors.append(f"{at}.events: must be a list of event names")
          else:
            for e in cevents:
              if e not in events:
                errors.append(
                    f"{at}.events: '{e}' is not declared in manifest 'events'"
                )
        if "schemes" in spec:
          cschemes = spec["schemes"]
          if not isinstance(cschemes, list) or not all(
              isinstance(s, str) and bool(_SCHEME_RE.match(s)) for s in cschemes
          ):
            errors.append(
                f"{at}.schemes: must be lowercase scheme names without ':'"
            )

  security = manifest.get("security", {})
  if not isinstance(security, dict):
    errors.append(f"{where}: 'security' must be an object")
    return errors
  for k in security:
    if k not in _SECURITY_KEYS:
      errors.append(f"{where}: unknown field 'security.{k}'")
  if "untrusted_routes" in security and security["untrusted_routes"] not in (
      "allowed",
      "blocked",
  ):
    errors.append(
        f"{where}: 'security.untrusted_routes' must be allowed or blocked"
    )
  if "network" in security:
    net = security["network"]
    if not isinstance(net, list) or not all(
        isinstance(s, str) and bool(_SCHEME_RE.match(s)) for s in net
    ):
      errors.append(
          f"{where}: 'security.network' must be lowercase scheme names"
          " without ':'"
      )
  if "untrusted" in security:
    untrusted = security["untrusted"]
    if not isinstance(untrusted, dict):
      errors.append(f"{where}: 'security.untrusted' must be an object")
    else:
      for k in untrusted:
        if k != "allow":
          errors.append(f"{where}: unknown field 'security.untrusted.{k}'")
      allow = untrusted.get("allow")
      if not isinstance(allow, list) or not all(
          isinstance(c, str) and c for c in allow
      ):
        errors.append(
            f"{where}: 'security.untrusted.allow' must be a list of"
            " capability names"
        )
      else:
        for c in allow:
          if c not in declared_caps:
            errors.append(
                f"{where}: 'security.untrusted.allow' lists undeclared"
                f" capability '{c}'"
            )
  return errors


def default_untrusted_policy(
    manifest: dict[str, Any],
) -> tuple[tuple[str, ...], bool]:
  """Returns `(untrusted_allow, untrusted_blocked)` from a validated manifest."""
  caps_obj = manifest.get("capabilities")
  caps = caps_obj if isinstance(caps_obj, dict) else {}
  declared = tuple(sorted(caps.keys()))
  security = (
      manifest.get("security")
      if isinstance(manifest.get("security"), dict)
      else {}
  )
  untrusted = security.get("untrusted")
  if isinstance(untrusted, dict) and isinstance(untrusted.get("allow"), list):
    allow = tuple(sorted(set(str(c) for c in untrusted["allow"])))
    blocked = security.get("untrusted_routes") == "blocked"
    if (
        not blocked
        and declared == ("network",)
        and not (caps.get("network") or {}).get("props")
        and "network" not in allow
    ):
      blocked = True
    return allow, blocked
  if security.get("untrusted_routes", "blocked") == "allowed":
    return declared, False
  return (), True


def _is_source_spec(value: Any) -> bool:
  """A script module source: a path, or a non-empty list of candidate paths."""
  if isinstance(value, str):
    return bool(value)
  return (
      isinstance(value, list)
      and bool(value)
      and all(isinstance(c, str) and c for c in value)
  )


_AOT_KEYS = frozenset([
    "source",
    "inputs",
    "client_only_props",
    "client_only_events",
    "hit_events",
    "script_handlers",
    "max_hit_regions",
    "source_toggle_prop",
    "client_runtime",
    "markdown_fences",
    "route_extensions",
    "route_state_input",
])
_AOT_STRING_LISTS = (
    "inputs",
    "client_only_props",
    "client_only_events",
    "markdown_fences",
    "route_extensions",
)


def _is_string_list(value: Any) -> bool:
  return isinstance(value, list) and all(isinstance(v, str) for v in value)


def _validate_aot(aot: Any, where: str) -> list[str]:
  """Problems in a manifest's `aot` block (README.md §8.3)."""
  if not isinstance(aot, dict):
    return [f"{where}: 'aot' must be an object"]
  errors = [
      f"{where}: unknown field 'aot.{key}'"
      for key in aot
      if key not in _AOT_KEYS
  ]
  source = aot.get("source", {})
  if not isinstance(source, dict) or not isinstance(source.get("prop"), str):
    errors.append(f"{where}: 'aot.source' must be {{\"prop\": name, ...}}")
  for key in _AOT_STRING_LISTS:
    if key in aot and not _is_string_list(aot[key]):
      errors.append(f"{where}: 'aot.{key}' must be a list of strings")
  hits = aot.get("hit_events", [])
  if not isinstance(hits, list) or not all(
      isinstance(h, dict) and isinstance(h.get("event"), str) for h in hits
  ):
    errors.append(f"{where}: 'aot.hit_events' must be [{{\"event\": name}}]")
  if not isinstance(aot.get("route_state_input", ""), str):
    errors.append(f"{where}: 'aot.route_state_input' must be a string")
  if aot.get("script_handlers", "merge") not in ("merge", "client"):
    errors.append(f"{where}: 'aot.script_handlers' must be merge or client")
  if aot.get("client_runtime", "auto") not in ("auto", "enabled", "disabled"):
    errors.append(
        f"{where}: 'aot.client_runtime' must be auto, enabled or disabled"
    )
  limit = aot.get("max_hit_regions", 1)
  if not isinstance(limit, int) or isinstance(limit, bool) or limit < 1:
    errors.append(f"{where}: 'aot.max_hit_regions' must be a positive integer")
  return errors


DIALECTS = ("compose", "swiftui", "flutter")

_DIALECT_KEYS = frozenset([
    "standalone_hint",
    "aliases",
    "events",
    "pub_package",
    "literal_strings",
    "default_args",
    "constructors",
])

_CONSTRUCTOR_ARG_KEYS = frozenset(
    ["from", "to", "values", "otherwise", "arrow_body"]
)


def _is_string_map(value: Any) -> bool:
  return isinstance(value, dict) and all(
      isinstance(v, str) for v in value.values()
  )


def _constructor_errors(ctors: Any, at: str) -> list[str]:
  """Problems in a dialect's `constructors` table."""
  if not isinstance(ctors, dict):
    return [f"{at}.constructors' must be an object"]
  errors = []
  for name, ctor in ctors.items():
    args = ctor.get("args") if isinstance(ctor, dict) else None
    if not isinstance(args, list):
      errors.append(f'{at}.constructors.{name}\' must be {{"args": [...]}}')
      continue
    for arg in args:
      ok = (
          isinstance(arg, dict)
          and set(arg) <= _CONSTRUCTOR_ARG_KEYS
          and isinstance(arg.get("from"), (str, int))
          and not isinstance(arg.get("from"), bool)
          and isinstance(arg.get("to"), str)
          and _is_string_map(arg.get("values", {}))
          and isinstance(arg.get("otherwise", ""), str)
          and isinstance(arg.get("arrow_body", False), bool)
      )
      if not ok:
        errors.append(
            f"{at}.constructors.{name}.args' entries must be"
            ' {"from": name or index, "to": prop, ...}'
        )
  return errors


def _validate_dialects(dialects: Any, where: str) -> list[str]:
  """Problems in a manifest's `dialects` block (README.md §8.4)."""
  if not isinstance(dialects, dict):
    return [f"{where}: 'dialects' must be an object"]
  errors = []
  for dialect, block in dialects.items():
    at = f"{where}: 'dialects.{dialect}"
    if dialect not in DIALECTS:
      errors.append(f"{where}: unknown dialect 'dialects.{dialect}'")
      continue
    if not isinstance(block, dict):
      errors.append(f"{at}' must be an object")
      continue
    errors.extend(
        f"{at}.{key}' is not a known field"
        for key in block
        if key not in _DIALECT_KEYS
    )
    for key in ("standalone_hint", "pub_package"):
      if key in block and not isinstance(block[key], str):
        errors.append(f"{at}.{key}' must be a string")
    for key in ("aliases", "literal_strings"):
      if key in block and not _is_string_list(block[key]):
        errors.append(f"{at}.{key}' must be a list of strings")
    for key in ("events", "default_args"):
      if key in block and not _is_string_map(block[key]):
        errors.append(f"{at}.{key}' must map names to strings")
    if "constructors" in block:
      errors.extend(_constructor_errors(block["constructors"], at))
  return errors


def _validate_script_modules(manifest: dict[str, Any], where: str) -> list[str]:
  if "script_modules" not in manifest:
    return []
  modules = manifest["script_modules"]
  if not isinstance(modules, list):
    return [f"{where}: 'script_modules' must be a list"]
  errors: list[str] = []
  names: set[str] = set()
  for i, m in enumerate(modules):
    at = f"{where}: script_modules[{i}]"
    if not isinstance(m, dict):
      errors.append(f"{at} must be an object")
      continue
    for key in m:
      if key not in _SCRIPT_MODULE_KEYS:
        errors.append(f"{at}: unknown field '{key}'")
    name = script_module_name(manifest, m)
    if not _MODULE_NAME_RE.match(name):
      errors.append(f"{at}: 'name' must be 1-128 of [A-Za-z0-9@/._:-]")
    elif name in names:
      errors.append(f"{at}: duplicate module name '{name}'")
    names.add(name)
    sources = m.get("sources")
    if (
        not isinstance(sources, list)
        or not sources
        or not all(_is_source_spec(src) for src in sources)
    ):
      errors.append(
          f"{at}: 'sources' must be a non-empty list of paths (or lists of"
          " candidate paths)"
      )
    chunks = m.get("chunks")
    if chunks is not None:
      if not isinstance(chunks, dict):
        errors.append(f"{at}: 'chunks' must be an object mapping chunk ids")
      else:
        for chunk_id, chunk_srcs in chunks.items():
          if not isinstance(chunk_id, str) or not _CHUNK_ID_RE.match(chunk_id):
            errors.append(
                f"{at}: invalid chunk id '{chunk_id}' (expected"
                " ^[a-z0-9][a-z0-9_-]{0,63}$)"
            )
          if (
              not isinstance(chunk_srcs, list)
              or not chunk_srcs
              or not all(_is_source_spec(src) for src in chunk_srcs)
          ):
            errors.append(
                f"{at}: chunks['{chunk_id}'] must be a non-empty list of"
                " paths (or lists of candidate paths)"
            )
    limits = m.get("limits")
    if limits is not None and not isinstance(limits, (str, dict)):
      errors.append(f"{at}: 'limits' must be a path or an object")
    exts = m.get("kernel_extensions", [])
    if not isinstance(exts, list) or not all(
        isinstance(e, str) and _MODULE_NAME_RE.match(e) for e in exts
    ):
      errors.append(f"{at}: 'kernel_extensions' must be a list of names")
    platforms = m.get("platforms", list(SCRIPT_MODULE_PLATFORMS))
    if (
        not isinstance(platforms, list)
        or not platforms
        or not all(p in SCRIPT_MODULE_PLATFORMS for p in platforms)
    ):
      errors.append(
          f"{at}: 'platforms' must be a non-empty subset of"
          f" {list(SCRIPT_MODULE_PLATFORMS)}"
      )
  return errors


def _validate_build(build: Any, where: str) -> list[str]:
  if build is None:
    return []
  if not isinstance(build, dict):
    return [f"{where}: 'build' must be an object"]
  errors = [
      f"{where}: unknown field 'build.{k}'"
      for k in build
      if k not in ("command", "outputs", "inputs")
  ]
  for key, required in (
      ("command", True),
      ("outputs", True),
      ("inputs", False),
  ):
    value = build.get(key)
    if value is None and not required:
      continue
    if (
        not isinstance(value, list)
        or not value
        or not all(isinstance(v, str) and v for v in value)
    ):
      errors.append(
          f"{where}: 'build.{key}' must be a non-empty list of strings"
      )
  for out in build.get("outputs") or []:
    if isinstance(out, str) and (os.path.isabs(out) or ".." in out.split("/")):
      errors.append(f"{where}: 'build.outputs' must stay inside the package")
  return errors


def script_module_name(manifest: dict[str, Any], module: dict[str, Any]) -> str:
  """A module's name: its own `name`, or the package's name."""
  name = module.get("name")
  return name if isinstance(name, str) else str(manifest.get("name", ""))


def _validate_prop(spec: Any, where: str, types: dict[str, Any]) -> list[str]:
  if not isinstance(spec, dict):
    return [f"{where}: must be an object"]
  errors = []
  ptype = spec.get("type")
  if ptype not in _PROP_TYPES:
    errors.append(f"{where}: unknown type {ptype!r}")
  if ptype == "enum":
    values = spec.get("values")
    if not isinstance(values, list) or not values:
      errors.append(f"{where}: enum needs 'values'")
    elif "default" in spec and spec["default"] not in values:
      errors.append(
          f"{where}: default {spec['default']!r} is not one of {values}"
      )
  if ptype == "list":
    items = spec.get("items")
    if not isinstance(items, str) or (
        items not in _PROP_TYPES and items not in types
    ):
      errors.append(
          f"{where}: list 'items' must be a prop type or a name in 'types'"
      )
  platforms = spec.get("platforms")
  if platforms is not None and (
      not isinstance(platforms, list)
      or any(p not in ALL_PLATFORMS for p in platforms)
  ):
    errors.append(f"{where}: 'platforms' must list {', '.join(ALL_PLATFORMS)}")
  if "required" in spec and not isinstance(spec["required"], bool):
    errors.append(f"{where}: 'required' must be a boolean")
  return errors


def infer_implicit_manifest(folder: str) -> dict[str, Any]:
  """Infers a manifest for a legacy `src/native_views/<Folder>/` directory."""
  view = os.path.basename(os.path.normpath(folder))
  manifest: dict[str, Any] = {
      "name": f"{LOCAL_PREFIX}{view}",
      "version": "1.0.0",
      "contract": "^3",
      "component": view,
      # Local views were never route-gated; keep that behaviour.
      "security": {"untrusted_routes": "allowed"},
  }

  kt = _first_existing(
      folder,
      ["android.kt", f"{view}.kt", f"android/{view}.kt", "android/android.kt"],
  )
  if kt:
    manifest["android"] = {
        "sources": [os.path.relpath(kt, folder)],
        "register": _scrape_kotlin_register(kt, view),
    }
  swift = _first_existing(
      folder,
      ["ios.swift", f"{view}.swift", f"ios/{view}.swift", "ios/ios.swift"],
  )
  if swift:
    manifest["ios"] = {
        "sources": [os.path.relpath(swift, folder)],
        "register": _scrape_swift_register(swift, view),
    }
  macos_swift = _first_existing(
      folder,
      ["macos.swift", f"macos/{view}.swift", "macos/macos.swift"],
  )
  if macos_swift:
    manifest["macos"] = {
        "sources": [os.path.relpath(macos_swift, folder)],
        "register": _scrape_swift_register(macos_swift, view),
    }
  dart = _first_existing(
      folder,
      [
          "flutter.dart",
          f"{view}.dart",
          f"flutter/{view}.dart",
          "flutter/flutter.dart",
      ],
  )
  if dart:
    manifest["flutter"] = {
        "sources": [os.path.relpath(dart, folder)],
        "register": _scrape_dart_register(dart, view),
    }
  web_files = [
      f
      for f in (*_LEGACY_WEB_ENTRIES, "web.css")
      if os.path.isfile(os.path.join(folder, f))
  ]
  entries = [f for f in web_files if f in _LEGACY_WEB_ENTRIES]
  if entries:
    # The SSR template (web.html) and the bridge module (web.mjs / web.js)
    # can coexist; the first is the entry and the rest are staged as assets.
    web_block: dict[str, Any] = {"entry": entries[0]}
    rest = [f for f in web_files if f != entries[0]]
    if rest:
      web_block["assets"] = rest
    manifest["web"] = web_block
  return manifest


def _first_existing(folder: str, rels: list[str]) -> str | None:
  for rel in rels:
    p = os.path.join(folder, rel)
    if os.path.isfile(p):
      return p
  return None


def _scrape_kotlin_register(path: str, view: str) -> str:
  with open(path, "r", encoding="utf-8") as f:
    content = f.read()
  pkg = re.search(r"^\s*package\s+([A-Za-z0-9_.]+)", content, re.MULTILINE)
  fn = re.search(r"fun\s+(register[A-Za-z0-9_]*)\s*\(", content)
  func = fn.group(1) if fn else f"register{view}"
  return f"{pkg.group(1)}.{func}" if pkg else func


def _scrape_swift_register(path: str, view: str) -> str:
  with open(path, "r", encoding="utf-8") as f:
    content = f.read()
  fn = re.search(r"func\s+(register[A-Za-z0-9_]*)\s*\(", content)
  return fn.group(1) if fn else f"register{view}"


def _scrape_dart_register(path: str, view: str) -> str:
  with open(path, "r", encoding="utf-8") as f:
    content = f.read()
  fn = re.search(
      r"(?:void|Future<void>)\s+(register[A-Za-z0-9_]*)\s*\(", content
  )
  return fn.group(1) if fn else f"register{view}"


def load_package(
    root: str, source: dict[str, Any], hermetic: bool = False
) -> Package:
  """Loads (or infers) the manifest in `root` and validates it.

  `hermetic` is for a Bazel action, which sees only its declared inputs and may
  link each one to an unrelated directory (a content-addressed store). Where the
  links of a local ("path") package lead then says nothing about the package,
  and they are not checked: that includes third-party code declared by path.
  """
  root = os.path.abspath(root)
  if not os.path.isdir(root):
    raise PackageError(f"native view package directory not found: {root}")
  manifest_path = os.path.join(root, MANIFEST_NAME)
  implicit = not os.path.exists(manifest_path)
  if implicit:
    manifest = infer_implicit_manifest(root)
  else:
    try:
      with open(manifest_path, "r", encoding="utf-8") as f:
        manifest = json.load(f)
    except (OSError, ValueError) as e:
      raise PackageError(f"{manifest_path}: {e}") from e
  where = (
      os.path.relpath(manifest_path) if not implicit else f"{root} (implicit)"
  )
  errors = validate_manifest(manifest, where)
  if errors:
    raise PackageError(
        "invalid native view manifest:\n  " + "\n  ".join(errors)
    )

  default_allow, default_blocked = default_untrusted_policy(manifest)
  pkg = Package(
      name=manifest["name"],
      version=manifest["version"],
      component=manifest["component"],
      root=root,
      manifest=manifest,
      source=source,
      implicit=implicit,
      untrusted_allow=default_allow,
      untrusted_origins=(),
      untrusted_blocked=default_blocked,
      has_policy_override=False,
  )
  if not contract_supported(manifest["contract"]):
    supported = "..".join((str(SUPPORTED_SDK_CONTRACTS[0]), str(SDK_CONTRACT)))
    raise PackageError(
        f"{pkg.name}@{pkg.version} implements native view contract"
        f" '{manifest['contract']}', but this SDK implements contract"
        f" {SDK_CONTRACT} (supports {supported}). Upgrade the package or the"
        " SDK."
    )
  for platform in ("android", "ios", "macos", "flutter"):
    if isinstance(manifest.get(platform), dict) and not pkg.sources(platform):
      raise PackageError(
          f"{pkg.name}: '{platform}.sources' matched no files in {root}"
      )
  entry = pkg.web_entry()
  if entry and not os.path.isfile(entry):
    raise PackageError(f"{pkg.name}: web entry not found: {entry}")
  web_hf = pkg.web_host_functions()
  if web_hf:
    if not os.path.isfile(web_hf):
      raise PackageError(f"{pkg.name}: web host_functions not found: {web_hf}")
  assets = pkg.web_assets()
  module_files = [
      (path, key)
      for key in ("module", "module_types")
      if (path := _package_file(pkg, key))
  ]
  for path, key in module_files:
    if not os.path.isfile(path):
      raise PackageError(f"{pkg.name}: {key} not found: {path}")
  # First-party packages ship with this tool, and a build may link each of their
  # files to an unrelated directory (a content-addressed store), so where the
  # links lead says nothing about them. The manifest already rejects `..`.
  if "first_party" not in source and not (hermetic and "path" in source):
    real_root = os.path.realpath(root)
    if entry:
      _check_real_confinement(
          pkg.name, root, real_root, source, entry, "web entry"
      )
    if web_hf:
      _check_real_confinement(
          pkg.name, root, real_root, source, web_hf, "web host_functions"
      )
    for asset in assets:
      _check_real_confinement(
          pkg.name, root, real_root, source, asset, "web asset"
      )
    for path, key in module_files:
      _check_real_confinement(
          pkg.name, root, real_root, source, path, key
      )
  if (
      entry
      and entry.endswith((".html", ".htm"))
      and not bool(manifest.get("children"))
  ):
    with open(entry, encoding="utf-8", errors="replace") as f:
      if "${children" in f.read():
        raise PackageError(
            f"{pkg.name}: {os.path.relpath(entry, root)} uses ${{children}}."
            " Native views take no children unless manifest sets"
            ' "children": true (contract 4); write ${fallback||} for the'
            " per-instance fallback."
        )
  _verify_binaries(pkg)
  return pkg


def _verify_binaries(pkg: Package) -> None:
  for b in pkg.manifest.get("binaries", []):
    path = os.path.join(pkg.root, b["path"])
    if not os.path.isfile(path):
      raise PackageError(f"{pkg.name}: binary not found: {b['path']}")
    digest = _sha256_file(path)
    if digest != b["sha256"]:
      raise PackageError(
          f"{pkg.name}: binary {b['path']} has sha256 {digest}, manifest"
          f" expects {b['sha256']}"
      )


# ---------------------------------------------------------------------------
# Resolution
# ---------------------------------------------------------------------------


def default_first_party_root() -> str:
  """`native_views/` beside `tools/` in the Aether tree."""
  return os.path.join(
      os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
      "native_views",
  )


def resolve_app_packages(
    app_dir: str,
    config: dict[str, Any],
    first_party_root: str | None = None,
    hermetic: bool = False,
) -> list[Package]:
  """Resolves the app's `native_views` to packages, sorted by name.

  `hermetic`: see `load_package`.
  """
  app_dir = os.path.abspath(app_dir)
  first_party_root = first_party_root or default_first_party_root()
  spec = config.get("native_views")
  packages: list[Package] = []

  if spec is None:
    local_dir = os.path.join(app_dir, "src", "native_views")
    if os.path.isdir(local_dir):
      for folder in sorted(os.listdir(local_dir)):
        path = os.path.join(local_dir, folder)
        if os.path.isdir(path) and not folder.startswith("."):
          rel = os.path.relpath(path, app_dir)
          packages.append(load_package(path, {"path": rel}, hermetic))
  elif not isinstance(spec, dict):
    raise PackageError(
        "'native_views' in aether_app_config.json must be an object"
    )
  else:
    for key, value in spec.items():
      packages.append(
          _resolve_entry(app_dir, first_party_root, key, value, hermetic)
      )

  _check_unique(packages)
  return sorted(packages, key=lambda p: p.name)


def _normalize_untrusted_origin(raw: Any, where: str) -> str:
  """Validates and normalizes a concrete `scheme://host[:port]` origin."""
  if not isinstance(raw, str):
    raise PackageError(f"{where}: origin entries must be strings, got {raw!r}")
  trimmed = raw.strip()
  if "://" not in trimmed or "*" in trimmed:
    raise PackageError(
        f"{where}: origin {raw!r} must be a concrete 'https://host' or"
        " 'wss://host' origin (wildcards are not allowed)"
    )
  scheme, rest = trimmed.split("://", 1)
  scheme = scheme.lower()
  if scheme not in ("https", "wss", "http", "ws"):
    raise PackageError(
        f"{where}: origin {raw!r} has unsupported scheme '{scheme}'"
    )
  if any(ch in rest for ch in ("/", "?", "#", "@")) or not rest:
    raise PackageError(
        f"{where}: origin {raw!r} must include only scheme and host[:port]"
    )
  if rest.startswith("["):
    end = rest.find("]")
    if end < 0:
      raise PackageError(f"{where}: malformed IPv6 host in origin {raw!r}")
    host = rest[: end + 1].lower()
    tail = rest[end + 1 :]
    port_str = tail[1:] if tail.startswith(":") else ""
    if tail and not tail.startswith(":"):
      raise PackageError(f"{where}: malformed port in origin {raw!r}")
  elif ":" in rest:
    host_raw, port_str = rest.rsplit(":", 1)
    host = host_raw.lower()
  else:
    host = rest.lower()
    port_str = ""
  if not host:
    raise PackageError(f"{where}: empty host in origin {raw!r}")
  if port_str:
    if not port_str.isdigit() or not (1 <= int(port_str) <= 65535):
      raise PackageError(f"{where}: invalid port in origin {raw!r}")
    port = int(port_str)
    default_port = (scheme in ("https", "wss") and port == 443) or (
        scheme in ("http", "ws") and port == 80
    )
    if not default_port:
      return f"{scheme}://{host}:{port}"
  return f"{scheme}://{host}"


def _apply_app_untrusted_override(
    pkg: Package, key: str, entry: Any
) -> Package:
  """Applies an app-level `untrusted` capability policy from `native_views[key]`."""
  if not isinstance(entry, dict) or "untrusted" not in entry:
    return pkg
  where = f"native_views['{key}'].untrusted"
  override = entry["untrusted"]
  declared = set(pkg.declared_capabilities())
  default_allow_set = set(pkg.untrusted_allow)

  if override == "blocked":
    return dataclasses.replace(
        pkg,
        untrusted_allow=(),
        untrusted_origins=(),
        untrusted_blocked=True,
        has_policy_override=True,
    )
  if override == "allowed":
    widened = (declared - default_allow_set) & ORIGIN_REQUIRED_CAPABILITIES
    if widened:
      names = ", ".join(sorted(widened))
      raise PackageError(
          f"{where}: widening {names} on untrusted routes requires an object"
          ' with non-empty "origins" (e.g. {"allow": [...], "origins":'
          ' ["https://example.com"]})'
      )
    return dataclasses.replace(
        pkg,
        untrusted_allow=tuple(sorted(declared)),
        untrusted_origins=(),
        untrusted_blocked=False,
        has_policy_override=True,
    )
  if not isinstance(override, dict):
    raise PackageError(
        f'{where} must be {{"allow": [...], "origins"?: [...]}} or "blocked"'
    )
  for field in override:
    if field not in ("allow", "origins"):
      raise PackageError(f"{where}: unknown field '{field}'")
  allow_raw = override.get("allow")
  if not isinstance(allow_raw, list) or not all(
      isinstance(c, str) and c for c in allow_raw
  ):
    raise PackageError(f"{where}.allow must be a list of capability names")
  for cap in allow_raw:
    if cap not in declared:
      raise PackageError(
          f"{where}.allow lists capability '{cap}', which {pkg.name} does not"
          f" declare (declared: {sorted(declared)})"
      )
  allow_tuple = tuple(sorted(set(allow_raw)))
  origins_raw = override.get("origins")
  origins_list: list[str] = []
  if origins_raw is not None:
    if not isinstance(origins_raw, list):
      raise PackageError(f"{where}.origins must be a list of origins")
    for item in origins_raw:
      norm = _normalize_untrusted_origin(item, f"{where}.origins")
      if norm not in origins_list:
        origins_list.append(norm)

  widened_sensitive = (
      set(allow_tuple) - default_allow_set
  ) & ORIGIN_REQUIRED_CAPABILITIES
  if widened_sensitive and not origins_list:
    names = ", ".join(sorted(widened_sensitive))
    raise PackageError(
        f"{where}: widening {names} beyond {pkg.name}'s default"
        f" ({sorted(default_allow_set)}) on untrusted routes requires a"
        ' non-empty "origins" allowlist'
    )

  caps_obj = pkg.manifest.get("capabilities") or {}
  blocked = (
      pkg.declared_capabilities() == ("network",)
      and not (caps_obj.get("network") or {}).get("props")
      and "network" not in allow_tuple
  )
  return dataclasses.replace(
      pkg,
      untrusted_allow=allow_tuple,
      untrusted_origins=tuple(origins_list),
      untrusted_blocked=blocked,
      has_policy_override=True,
  )


def _with_client_runtime(pkg: Package) -> Package:
  """`pkg` with its manifest's `aot.client_runtime` (`enabled` without `aot`)."""
  aot = pkg.manifest.get("aot")
  mode = (
      aot.get("client_runtime", "auto") if isinstance(aot, dict) else "enabled"
  )
  if pkg.client_runtime == mode:
    return pkg
  return dataclasses.replace(pkg, client_runtime=mode)


def _encode_varint(n: int) -> bytes:
  out = bytearray()
  while n >= 0x80:
    out.append((n & 0x7F) | 0x80)
    n >>= 7
  out.append(n)
  return bytes(out)


def _custom_type_wire_needle(component: str) -> bytes:
  """Protobuf wire bytes for `UINode.custom_type = <component>` (field 134)."""
  comp_bytes = component.encode("utf-8")
  return (
      _encode_varint((134 << 3) | 2)
      + _encode_varint(len(comp_bytes))
      + comp_bytes
  )


def _is_screen_or_bundle_pb(filename: str) -> bool:
  if not filename.endswith(".pb"):
    return False
  if filename in ("tokens.pb", "style_table.pb"):
    return False
  if filename.startswith(("tokens.", "styles.", "style_rules.")):
    return False
  return True


def _collect_screen_pb_files(
    dist_dirs: list[str] | tuple[str, ...],
) -> list[str]:
  """Collects compiled screen and bundle `.pb` files under `dist_dirs`."""
  pb_files: list[str] = []
  seen: set[str] = set()
  for d in dist_dirs:
    if not d or not os.path.isdir(d):
      continue
    for root, dirnames, filenames in os.walk(d):
      dirnames[:] = sorted(
          dn for dn in dirnames if dn not in ("native_views", "node_modules")
      )
      for fn in sorted(filenames):
        if _is_screen_or_bundle_pb(fn):
          full = os.path.abspath(os.path.join(root, fn))
          if full not in seen:
            seen.add(full)
            pb_files.append(full)
  return pb_files


def filter_client_runtime_packages(
    packages: list[Package],
    dist_dirs: list[str] | tuple[str, ...] | str | None = None,
) -> list[Package]:
  """Filters `packages` by each package's `client_runtime` (manifest `aot`).

  - `"enabled"`: always stages the package's client runtime/compiler.
  - `"auto"`: omits the package when compiled `.pb` screens exist in `dist_dirs`
    and none emit `UINode.custom_type == pkg.component` (zero client bytes).
  - `"disabled"`: never stages the package, and raises `PackageError` if any
    compiled `.pb` screen emits `UINode.custom_type == pkg.component`.

  Args:
    packages: Resolved native view packages declared by the app.
    dist_dirs: Output directories holding compiled `.pb` screen payloads.

  Returns:
    The subset of `packages` whose client-side compiler/runtime should be
    staged.

  Raises:
    PackageError: If a package has `client_runtime == "disabled"` while a
      compiled `.pb` screen requires its Tier-3 `NativeView`.
  """
  if not packages:
    return []
  if all(p.client_runtime == "enabled" for p in packages):
    return list(packages)
  if isinstance(dist_dirs, str):
    dirs: list[str] = [dist_dirs]
  elif dist_dirs is None:
    dirs = []
  else:
    dirs = list(dist_dirs)

  pb_files = _collect_screen_pb_files(dirs)
  pb_payloads: list[tuple[str, bytes]] = []
  for p in pb_files:
    try:
      with open(p, "rb") as f:
        pb_payloads.append((p, f.read()))
    except OSError:
      continue

  has_compiled_pbs = bool(pb_payloads)
  kept: list[Package] = []
  for pkg in packages:
    mode = pkg.client_runtime
    if mode == "enabled":
      kept.append(pkg)
      continue
    needle = _custom_type_wire_needle(pkg.component)
    hit_path = next((p for p, data in pb_payloads if needle in data), None)
    if mode == "disabled":
      if hit_path is not None:
        raise PackageError(
            f"{pkg.name}: its manifest's aot.client_runtime is 'disabled', but"
            f" compiled payload '{os.path.basename(hit_path)}' requires"
            f" <{pkg.component}>'s Tier-3 client compiler"
        )
      continue
    # mode == "auto"
    if not has_compiled_pbs or hit_path is not None:
      kept.append(pkg)
  return kept


def _is_valid_relative_subpath(value: Any) -> bool:
  """Returns whether `value` is a non-empty, slash-separated subpath inside a package."""
  if (
      not isinstance(value, str)
      or not value
      or os.path.isabs(value)
      or value.startswith(("/", "\\"))
      or "\\" in value
      or re.match(r"^[A-Za-z]:", value)
  ):
    return False
  parts = [p for p in value.split("/") if p]
  if not parts or ".." in parts or parts[-1] == ".":
    return False
  norm = posixpath.normpath(value)
  return norm not in ("", ".", "..") and not norm.startswith("../")


def _check_real_confinement(
    pkg_name: str,
    root: str,
    real_root: str,
    source: dict[str, Any],
    path: str,
    label: str,
) -> None:
  real_path = os.path.realpath(path)
  try:
    if (
        os.path.commonpath([real_root, real_path]) == real_root
        and real_path != real_root
    ):
      return
  except ValueError:
    pass

  # A runfiles tree for a local ("path") package is a real directory whose files,
  # the manifest included, each link to the same relative path in the real
  # package directory. Remote sources ("git"/"npm") never qualify.
  manifest_file = os.path.join(root, MANIFEST_NAME)
  if "path" in source and os.path.islink(path) and os.path.islink(manifest_file):
    real_manifest_dir = os.path.dirname(os.path.realpath(manifest_file))
    rel = os.path.relpath(path, root)
    if real_path == os.path.normpath(os.path.join(real_manifest_dir, rel)):
      return

  raise PackageError(f"{pkg_name}: {label} escapes package root: {path}")


def _check_entry_keys(
    key: str, value: dict[str, Any], allowed: set[str]
) -> None:
  for field in value:
    if field not in allowed:
      raise PackageError(f"native_views['{key}']: unknown field '{field}'")


def _resolve_entry(
    app_dir: str,
    first_party_root: str,
    key: str,
    value: Any,
    hermetic: bool = False,
) -> Package:
  if (
      key.startswith("./")
      or key.startswith("../")
      or (isinstance(value, dict) and "path" in value)
  ):
    if isinstance(value, dict):
      _check_entry_keys(
          key,
          value,
          {"path", "untrusted", "allow_build"},
      )
    elif value is not None:
      raise PackageError(
          f"native_views['{key}'] path entry must be an object (e.g. {{}})"
      )
    rel = value["path"] if isinstance(value, dict) and "path" in value else key
    pkg = load_package(os.path.join(app_dir, rel), {"path": rel}, hermetic)
    if not key.startswith(".") and pkg.name != key:
      raise PackageError(
          f"native_views['{key}'] points at a package named '{pkg.name}'"
      )
    pkg = _apply_app_untrusted_override(pkg, key, value)
    return _with_client_runtime(pkg)

  if isinstance(value, dict) and "git" in value:
    _check_entry_keys(
        key,
        value,
        {
            "git",
            "tag",
            "rev",
            "branch",
            "subdir",
            "untrusted",
            "allow_build",
        },
    )
    pkg = _check_named(key, _resolve_git(app_dir, key, value))
    pkg = _apply_app_untrusted_override(pkg, key, value)
    return _with_client_runtime(pkg)
  if isinstance(value, dict) and "npm" in value:
    _check_entry_keys(key, value, {"npm", "untrusted", "allow_build"})
    pkg = _check_named(key, _resolve_npm(app_dir, key, value))
    pkg = _apply_app_untrusted_override(pkg, key, value)
    return _with_client_runtime(pkg)

  version_spec: str
  if isinstance(value, dict) and "version" in value:
    _check_entry_keys(
        key,
        value,
        {"version", "untrusted", "allow_build"},
    )
    if not isinstance(value["version"], str):
      raise PackageError(
          f"native_views['{key}'].version must be a version range string"
      )
    version_spec = value["version"]
  elif isinstance(value, str):
    version_spec = value
  else:
    raise PackageError(
        f"native_views['{key}'] must be a version range, a path, or a git / npm"
        " source"
    )
  if not key.startswith(FIRST_PARTY_SCOPE):
    raise PackageError(
        f"native_views['{key}']: only {FIRST_PARTY_SCOPE}* packages resolve"
        " from a bare version range; give a path, git or npm source"
    )
  if not _NAME_RE.match(key):
    raise PackageError(f"native_views['{key}']: invalid package name")
  folder = os.path.join(first_party_root, key[len(FIRST_PARTY_SCOPE) :])
  if not os.path.isfile(os.path.join(folder, MANIFEST_NAME)):
    raise PackageError(f"unknown first-party native view package '{key}'")
  pkg = load_package(folder, {"first_party": version_spec})
  if pkg.name != key:
    raise PackageError(
        f"{folder}: manifest name '{pkg.name}' doesn't match '{key}'"
    )
  if not satisfies(pkg.version, version_spec):
    raise PackageError(
        f"native_views['{key}'] wants '{version_spec}', but the available"
        f" version is {pkg.version}"
    )
  pkg = _apply_app_untrusted_override(pkg, key, value)
  return _with_client_runtime(pkg)


def _check_named(key: str, pkg: Package) -> Package:
  if pkg.name != key:
    raise PackageError(
        f"native_views['{key}'] points at a package named '{pkg.name}'"
    )
  return pkg


# Where remote sources are fetched, under the app (README §4).
FETCH_DIR = os.path.join(".aether", "native_views")
_GIT_REF_KEYS = ("tag", "rev", "branch")


def _git(args: list[str], cwd: str | None = None) -> str:
  git = shutil.which("git")
  if not git:
    raise PackageError("git sources need `git` on PATH")
  try:
    out = subprocess.run(
        [git, *args],
        cwd=cwd,
        check=True,
        capture_output=True,
        text=True,
        timeout=600,
    )
  except subprocess.CalledProcessError as e:
    raise PackageError(
        f"git {' '.join(args)} failed: {e.stderr.strip() or e}"
    ) from e
  except subprocess.TimeoutExpired as e:
    raise PackageError(f"git {' '.join(args)} timed out") from e
  return out.stdout.strip()


def _safe_dir_name(text: str) -> str:
  return re.sub(r"[^A-Za-z0-9._-]+", "_", text).strip("_") or "pkg"


def _resolve_git(app_dir: str, key: str, value: dict[str, Any]) -> Package:
  """`{"git": url, "tag" | "rev" | "branch": ref, "subdir"?: dir}` (README §7).

  Fetched once into `.aether/native_views/git/<name>@<ref>/`; a checkout that
  is already at the ref is reused, so builds work offline after the first.
  The resolved commit is recorded in `aether.lock.json`.
  """
  url = value["git"]
  if not isinstance(url, str) or not url:
    raise PackageError(f"native_views['{key}']: 'git' must be a URL")
  refs = [k for k in _GIT_REF_KEYS if k in value]
  if len(refs) != 1:
    raise PackageError(
        f"native_views['{key}']: a git source needs exactly one of tag, rev or"
        " branch"
    )
  ref = str(value[refs[0]])
  dest = os.path.join(app_dir, FETCH_DIR, "git", _safe_dir_name(f"{key}@{ref}"))
  if not os.path.isdir(os.path.join(dest, ".git")):
    if os.path.exists(dest):
      shutil.rmtree(dest)
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    _git(["init", "-q", dest])
    _git(["remote", "add", "origin", url], cwd=dest)
    fetch_ref = ref if refs[0] != "tag" else f"refs/tags/{ref}"
    _git(["fetch", "-q", "--depth", "1", "origin", fetch_ref], cwd=dest)
    _git(["checkout", "-q", "--detach", "FETCH_HEAD"], cwd=dest)
  commit = _git(["rev-parse", "HEAD"], cwd=dest)
  if refs[0] == "rev" and not commit.startswith(ref):
    raise PackageError(
        f"native_views['{key}']: checkout is at {commit}, wanted rev {ref}"
    )
  subdir = value.get("subdir", "")
  source = {"git": url, refs[0]: ref, "commit": commit}
  if subdir:
    source["subdir"] = subdir
  return load_package(os.path.join(dest, subdir), source)


def _find_node_module(app_dir: str, name: str) -> str | None:
  d = app_dir
  while True:
    candidate = os.path.join(d, "node_modules", *name.split("/"))
    if os.path.isfile(os.path.join(candidate, "package.json")):
      return candidate
    parent = os.path.dirname(d)
    if parent == d:
      return None
    d = parent


def _resolve_npm(app_dir: str, key: str, value: dict[str, Any]) -> Package:
  """`{"npm": range}`: the package npm installed in `node_modules` (README §7).

  The build never runs npm: `npm install` fetches (and `package-lock.json`
  pins) the tarball; this reads the manifest its `package.json` points at
  (`"aether": {"nativeView": "aether_native_view.json"}`).
  """
  wanted = value["npm"]
  if not isinstance(wanted, str):
    raise PackageError(f"native_views['{key}']: 'npm' must be a version range")
  root = _find_node_module(app_dir, key)
  if root is None:
    raise PackageError(
        f"native_views['{key}']: not installed. Run `npm install"
        f" {key}@'{wanted}'`."
    )
  try:
    with open(os.path.join(root, "package.json"), "r", encoding="utf-8") as f:
      package_json = json.load(f)
  except (OSError, ValueError) as e:
    raise PackageError(f"{root}/package.json: {e}") from e
  rel = (package_json.get("aether") or {}).get("nativeView")
  if not isinstance(rel, str) or os.path.basename(rel) != MANIFEST_NAME:
    raise PackageError(
        f'{key}: package.json has no "aether": {{"nativeView":'
        f' "{MANIFEST_NAME}"}}; it isn\'t an Aether native view package'
    )
  pkg = load_package(
      os.path.join(root, os.path.dirname(rel)),
      {"npm": wanted, "resolved": os.path.relpath(root, app_dir)},
  )
  if package_json.get("version") != pkg.version:
    raise PackageError(
        f"{key}: package.json version {package_json.get('version')} doesn't"
        f" match the manifest's {pkg.version}"
    )
  if not satisfies(pkg.version, wanted):
    raise PackageError(
        f"native_views['{key}'] wants '{wanted}', but node_modules has"
        f" {pkg.version}. Run `npm install {key}@'{wanted}'`."
    )
  return pkg


def _check_unique(packages: list[Package]) -> None:
  by_name: dict[str, Package] = {}
  by_component: dict[str, Package] = {}
  by_host_fn: dict[str, Package] = {}
  for p in packages:
    if p.name in by_name:
      raise PackageError(f"native view package '{p.name}' is listed twice")
    by_name[p.name] = p
    if p.component in by_component:
      raise PackageError(
          f"component '{p.component}' is exported by both"
          f" '{by_component[p.component].name}' and '{p.name}'"
      )
    by_component[p.component] = p
    for fn_id in sorted(p.host_functions()):
      if fn_id in by_host_fn:
        raise PackageError(
            f"host function '{fn_id}' is declared by both"
            f" '{by_host_fn[fn_id].name}' and '{p.name}'"
        )
      by_host_fn[fn_id] = p


# ---------------------------------------------------------------------------
# Lockfile
# ---------------------------------------------------------------------------


def _expand_globs(root: str, patterns: list[str]) -> list[str]:
  abs_root = os.path.abspath(root)
  out: set[str] = set()
  for pattern in patterns:
    if not _is_valid_relative_subpath(pattern):
      continue
    for match in glob.glob(os.path.join(abs_root, pattern), recursive=True):
      abs_match = os.path.abspath(match)
      try:
        confined = (
            os.path.commonpath([abs_root, abs_match]) == abs_root
            and abs_match != abs_root
        )
      except ValueError:
        confined = False
      if confined and os.path.isfile(abs_match):
        out.add(abs_match)
  return sorted(out)


def _sha256_file(path: str) -> str:
  h = hashlib.sha256()
  with open(path, "rb") as f:
    for chunk in iter(lambda: f.read(1 << 16), b""):
      h.update(chunk)
  return h.hexdigest()


def package_content_hash(pkg: Package) -> str:
  """SHA-256 over every file in the package (path and bytes), order-stable."""
  h = hashlib.sha256()
  for dirpath, dirnames, filenames in os.walk(pkg.root):
    dirnames[:] = sorted(d for d in dirnames if d not in _IGNORED_DIRS)
    for fname in sorted(filenames):
      path = os.path.join(dirpath, fname)
      rel = os.path.relpath(path, pkg.root).replace(os.sep, "/")
      h.update(rel.encode("utf-8") + b"\0")
      h.update(_sha256_file(path).encode("ascii") + b"\n")
  return h.hexdigest()


def _package_lock_entry(
    p: Package, lock_dir: str | None = None
) -> dict[str, Any]:
  entry: dict[str, Any] = {
      "version": p.version,
      "component": p.component,
      "source": p.source,
      "platforms": p.platforms(),
      "implicit": p.implicit,
      "integrity": "sha256-" + package_content_hash(p),
  }
  if bool(p.manifest.get("children")):
    entry["children"] = True
  if p.has_capability_policy():
    entry["policy"] = p.policy_metadata()
  module = _package_file(p, "module")
  if module and lock_dir and "first_party" not in p.source:
    # Where the compiler reads the package's `module`, from the lockfile; a
    # first-party one is embedded in the compiler.
    entry["module"] = os.path.relpath(module, lock_dir).replace(os.sep, "/")
  return entry


def lock_data(
    packages: list[Package], lock_dir: str | None = None
) -> dict[str, Any]:
  return {
      "lockfile_version": 1,
      "contract": SDK_CONTRACT,
      "packages": {p.name: _package_lock_entry(p, lock_dir) for p in packages},
  }


def write_lockfile(app_dir: str, packages: list[Package]) -> str:
  path = os.path.join(app_dir, LOCKFILE_NAME)
  data = lock_data(packages, app_dir)
  text = json.dumps(data, indent=2, sort_keys=True) + "\n"
  existing = None
  if os.path.exists(path):
    with open(path, "r", encoding="utf-8") as f:
      existing = f.read()
  if existing != text:
    with open(path, "w", encoding="utf-8") as f:
      f.write(text)
  return path


# ---------------------------------------------------------------------------
# Client versions
# ---------------------------------------------------------------------------


def client_version_for(config: dict[str, Any], platform: str) -> str:
  value = config.get("client_version", DEFAULT_CLIENT_VERSION)
  if isinstance(value, dict):
    value = value.get(platform, DEFAULT_CLIENT_VERSION)
  if not isinstance(value, str) or not re.fullmatch(r"[A-Za-z0-9._-]+", value):
    raise PackageError(f"invalid client_version {value!r} for {platform}")
  return value


def derive_native_views(
    packages: list[Package], platform: str
) -> dict[str, int]:
  return {p.name: p.major for p in packages if p.implements(platform)}


def _next_version_hint(version: str) -> str:
  m = re.fullmatch(r"([A-Za-z_.-]*)(\d+)", version)
  return f"{m.group(1)}{int(m.group(2)) + 1}" if m else f"{version}-next"


def mismatch_message(
    platform: str,
    version: str,
    recorded: dict[str, int],
    linked: dict[str, int],
) -> str:
  lines = [
      "error: native views linked by this build don't match"
      f" {CLIENT_VERSIONS_NAME} {platform}/{version}"
  ]
  width = max([len(n) for n in list(recorded) + list(linked)] + [1])
  for name in sorted(set(recorded) | set(linked)):
    if name in recorded and name in linked:
      if recorded[name] != linked[name]:
        lines.append(
            f"  changed  {name.ljust(width)}  {recorded[name]} ->"
            f" {linked[name]}"
        )
    elif name in linked:
      lines.append(f"  added    {name.ljust(width)}  {linked[name]}")
    else:
      lines.append(f"  removed  {name}")
  nxt = _next_version_hint(version)
  lines.append(
      'Released client versions are immutable. Set "client_version":'
      f' "{nxt}" in'
  )
  lines.append(
      f"aether_app_config.json and rebuild; the {nxt} entry will be written for"
      " you."
  )
  return "\n".join(lines)


def load_client_versions(app_dir: str) -> dict[str, Any]:
  path = os.path.join(app_dir, CLIENT_VERSIONS_NAME)
  if not os.path.exists(path):
    return {}
  try:
    with open(path, "r", encoding="utf-8") as f:
      data = json.load(f)
  except (OSError, ValueError) as e:
    raise PackageError(f"{path}: {e}") from e
  if not isinstance(data, dict):
    raise PackageError(f"{path}: must be a JSON object")
  for platform, pdata in data.items():
    if platform not in ALL_PLATFORMS:
      raise PackageError(f"{path}: unknown platform '{platform}'")
    versions = pdata.get("versions") if isinstance(pdata, dict) else None
    if not isinstance(versions, dict):
      raise PackageError(f"{path}: {platform}.versions must be an object")
    for vid, vdata in versions.items():
      views = vdata.get("native_views") if isinstance(vdata, dict) else None
      if not isinstance(views, dict) or "extends" in vdata:
        raise PackageError(
            f'{path}: {platform}/{vid} must be {{"native_views": {{package:'
            " major}} (the pre-package format with 'extends' is no longer"
            " supported)"
        )
      for key, major in views.items():
        if (
            not _NAME_RE.match(key)
            or not isinstance(major, int)
            or isinstance(major, bool)
        ):
          raise PackageError(
              f"{path}: {platform}/{vid}: '{key}': keys must be package names"
              " and values integer majors"
          )
  return data


def reconcile_client_versions(
    app_dir: str,
    config: dict[str, Any],
    packages: list[Package],
    platforms: tuple[str, ...] | None = None,
    write: bool = True,
) -> dict[str, str]:
  """Writes missing client version entries and fails on mismatches.

  Returns {platform: client_version}. Raises PackageError with the
  user-facing message (README.md §5) on the first mismatch. With
  `write=False` (hermetic builds, where the app is read-only) a missing entry
  is an error too.
  """
  active_platforms = (
      platforms if platforms is not None else configured_platforms(config)
  )
  data = load_client_versions(app_dir)
  changed = False
  stamped: dict[str, str] = {}
  for platform in active_platforms:
    version = client_version_for(config, platform)
    stamped[platform] = version
    linked = derive_native_views(packages, platform)
    pdata = data.setdefault(platform, {"default": version, "versions": {}})
    versions = pdata.setdefault("versions", {})
    if version in versions:
      recorded = versions[version]["native_views"]
      if recorded != linked:
        raise PackageError(
            mismatch_message(platform, version, recorded, linked)
        )
    else:
      versions[version] = {"native_views": linked}
      changed = True
    if pdata.get("default") != version:
      pdata["default"] = version
      changed = True
  if changed and not write:
    raise PackageError(
        f"{CLIENT_VERSIONS_NAME} has no entry for this build's client version"
        f" ({', '.join(f'{p} {v}' for p, v in sorted(stamped.items()))}). Run"
        " `bin/aether build` to record it, and commit the file."
    )
  if changed:
    path = os.path.join(app_dir, CLIENT_VERSIONS_NAME)
    with open(path, "w", encoding="utf-8") as f:
      json.dump(data, f, indent=2, sort_keys=True)
      f.write("\n")
  return stamped


# ---------------------------------------------------------------------------
# Registries
# ---------------------------------------------------------------------------

_GENERATED_HEADER = (
    "// Auto-generated by the Aether build from aether.lock.json. DO NOT EDIT."
)


def _kotlin_string_set(items: tuple[str, ...] | list[str]) -> str:
  if not items:
    return "emptySet()"
  inner = ", ".join(json.dumps(str(s)) for s in items)
  return f"setOf({inner})"


def _swift_string_set(items: tuple[str, ...] | list[str]) -> str:
  if not items:
    return "[]"
  inner = ", ".join(json.dumps(str(s)) for s in items)
  return f"Set([{inner}])"


def kotlin_registry(
    packages: list[Package],
    package_name: str = "com.google.aetherux.app.native",
) -> str:
  imports = set()
  calls = []
  for p in packages:
    if not p.implements("android"):
      continue
    symbol = p.register_symbol("android")
    if "." in symbol:
      pkg, fn = symbol.rsplit(".", 1)
      if pkg != package_name:
        imports.add(f"import {pkg}.{fn}")
    else:
      fn = symbol
    calls.append(f"    {fn}() // {p.name}@{p.version}")
    hf_symbol = p.register_host_functions_symbol("android")
    if hf_symbol and hf_symbol != symbol:
      if "." in hf_symbol:
        hf_pkg, hf_fn = hf_symbol.rsplit(".", 1)
        if hf_pkg != package_name:
          imports.add(f"import {hf_pkg}.{hf_fn}")
      else:
        hf_fn = hf_symbol
      calls.append(f"    {hf_fn}() // {p.name}@{p.version} host_functions")
    if p.has_capability_policy():
      imports.add("import com.google.aetherux.render.NativeViewPolicy")
      imports.add("import com.google.aetherux.render.NativeViews")
      origins_expr = (
          _kotlin_string_set(p.untrusted_origins)
          if p.untrusted_origins
          else "null"
      )
      calls.append(
          f"    NativeViews.configurePolicy({json.dumps(p.component)},"
          " NativeViewPolicy(declaredCapabilities ="
          f" {_kotlin_string_set(p.declared_capabilities())}, untrustedAllow ="
          f" {_kotlin_string_set(p.untrusted_allow)}, untrustedBlocked ="
          f" {str(p.untrusted_blocked).lower()}, networkSchemes ="
          f" {_kotlin_string_set(p.network_schemes())}, untrustedOrigins ="
          f" {origins_expr}))"
      )
  body = "\n".join(calls) or "    // No native view packages for this build."
  import_block = ("\n" + "\n".join(sorted(imports)) + "\n") if imports else ""
  return (
      f"{_GENERATED_HEADER}\npackage {package_name}\n{import_block}\n"
      "object NativeViewsRegistry {\n  fun registerAll() {\n"
      f"{body}\n  }}\n}}\n"
  )


def swift_registry(packages: list[Package], platform: str = "ios") -> str:
  calls: list[str] = []
  needs_sdk_import = False
  for p in packages:
    if not p.implements(platform):
      continue
    reg_symbol = p.register_symbol(platform)
    calls.append(f"    {reg_symbol}() // {p.name}@{p.version}")
    hf_symbol = p.register_host_functions_symbol(platform)
    if hf_symbol and hf_symbol != reg_symbol:
      calls.append(f"    {hf_symbol}() // {p.name}@{p.version} host_functions")
    if p.has_capability_policy():
      needs_sdk_import = True
      origins_expr = (
          _swift_string_set(p.untrusted_origins)
          if p.untrusted_origins
          else "nil"
      )
      calls.append(
          f"    NativeViews.configurePolicy({json.dumps(p.component)},"
          " NativeViewPolicy(declaredCapabilities:"
          f" {_swift_string_set(p.declared_capabilities())}, untrustedAllow:"
          f" {_swift_string_set(p.untrusted_allow)}, untrustedBlocked:"
          f" {str(p.untrusted_blocked).lower()}, networkSchemes:"
          f" {_swift_string_set(p.network_schemes())}, untrustedOrigins:"
          f" {origins_expr}))"
      )
  body = "\n".join(calls) or "    // No native view packages for this build."
  sdk_import = "import AetherUXSdk\n" if needs_sdk_import else ""
  return (
      f"{_GENERATED_HEADER}\n{sdk_import}import Foundation\n\npublic struct"
      " NativeViewsRegistry {\n  public static func registerAll()"
      f" {{\n{body}\n  }}\n}}\n"
  )


# The default `AppHostFunctions` of an app without `src/host_functions/android.kt`
# or `ios.swift`: the harness calls `registerAll` either way, so it needs one to
# compile.
_HOST_FUNCTIONS_HEADER = (
    "// Auto-generated by the Aether build: this app has no"
    " src/host_functions/{file}. DO NOT EDIT."
)


def kotlin_default_host_functions() -> str:
  return (
      _HOST_FUNCTIONS_HEADER.format(file="android.kt")
      + "\npackage com.google.aetherux.app.host\n\n"
      "object AppHostFunctions {\n"
      "  fun registerAll(app: android.content.Context) {}\n"
      "}\n"
  )


def swift_default_host_functions() -> str:
  return (
      _HOST_FUNCTIONS_HEADER.format(file="ios.swift")
      + "\nenum AppHostFunctions {\n  static func registerAll() {}\n}\n"
  )


def gradle_dependencies(packages: list[Package]) -> str:
  """`native_views.gradle.kts`: the Maven dependencies of the app's Android packages."""
  lines = [
      (
          "// Auto-generated by the Aether build from aether.lock.json. DO NOT"
          " EDIT."
      ),
      "dependencies {",
  ]
  for p in packages:
    if not p.implements("android"):
      continue
    for coord in p.manifest["android"].get("maven", []):
      lines.append(f'  add("implementation", "{coord}") // {p.name}')
  lines.append("}")
  return "\n".join(lines) + "\n"


def gradle_repositories(packages: list[Package]) -> str:
  """`native_views.repositories`: extra Maven repositories the app's Android packages need.

  Read by the harness's `settings.gradle.kts` into
  `dependencyResolutionManagement`, so an app without such a package resolves
  from Google and Maven Central only.

  Args:
    packages: The app's resolved packages.

  Returns:
    One URL per line (`android.maven_repositories`, e.g. JitPack), deduplicated.
  """
  urls: list[str] = []
  for p in packages:
    if not p.implements("android"):
      continue
    for url in p.manifest["android"].get("maven_repositories", []):
      if url not in urls:
        urls.append(url)
  return "".join(f"{u}\n" for u in urls)


def gradle_substitutions(packages: list[Package]) -> str:
  """`native_views.substitutions`: Maven modules built from a local checkout.

  A package whose engine publishes Android libraries declares
  `android.maven_local`: `{"local_path_env": VAR, "projects": {"group:artifact":
  "<dir under $VAR>"}}`. When `$VAR` is set, each module whose directory has a
  `build.gradle.kts` is substituted by that project (developing the engine),
  read
  by the harness's `settings.gradle.kts`.

  Args:
    packages: The app's resolved packages.

  Returns:
    One `group:artifact=<absolute project dir>` per line.
  """
  lines: list[str] = []
  for p in packages:
    if not p.implements("android"):
      continue
    local = p.manifest["android"].get("maven_local")
    if not isinstance(local, dict):
      continue
    root = os.environ.get(str(local.get("local_path_env", "")), "")
    if not root:
      continue
    for module, rel in sorted((local.get("projects") or {}).items()):
      project_dir = os.path.abspath(os.path.join(root, rel))
      if os.path.isfile(os.path.join(project_dir, "build.gradle.kts")):
        lines.append(f"{module}={project_dir}")
  return "".join(f"{line}\n" for line in lines)


def spm_source(dep: dict[str, Any]) -> tuple[str, str] | None:
  """Where an `spm` dependency comes from.

  Args:
    dep: A manifest `spm` entry. `local_path_env` names an environment variable
      that, when set, points at a local checkout to use instead of `url`
      (developing the package's engine); `path` may itself be `${VAR}`.

  Returns:
    `("path", dir)`, `("url", url)`, or None for a `${VAR}` path while unset.
  """
  local = (
      os.environ.get(dep.get("local_path_env", ""), "")
      if dep.get("local_path_env")
      else ""
  )
  if local:
    return ("path", local)
  if "path" in dep:
    raw = dep["path"]
    env_path = expand_env_path(raw)
    resolved = env_path if env_path is not None else raw
    return ("path", resolved) if resolved else None
  if "url" in dep:
    return ("url", dep["url"])
  return None


def swift_package_manifest(
    packages: list[Package],
    platform: str = "ios",
    include_sdk_targets: bool = True,
    core_lib_name: str = "aether_client_core_shared",
    app_name: str = "AetherApp",
) -> str:
  """The iOS / macOS harness `Package.swift`, with SDK and SPM dependencies."""
  target_name = (app_name or "AetherApp").strip() or "AetherApp"
  deps: list[str] = []
  products: list[str] = []
  if include_sdk_targets:
    products.extend([
        '                "AetherUXSdk",',
        '                "aether_client_core_shared",',
    ])
  seen: set[str] = set()
  for p in packages:
    if not p.implements(platform):
      continue
    for dep in p.platform_block(platform).get("spm", []):
      source = spm_source(dep)
      if source is None:
        continue
      if source[0] == "path":
        resolved_path = source[1]
        identity = (
            os.path.basename(resolved_path.rstrip("/"))
            or dep.get("product")
            or p.component
        )
        if resolved_path not in seen:
          seen.add(resolved_path)
          deps.append(
              f'        .package(path: "{resolved_path}"),  // {p.name}'
          )
        product = dep.get("product") or identity
        products.append(
            f'                .product(name: "{product}", package:'
            f' "{identity}"),'
        )
        continue
      url = dep["url"]
      identity = url.rstrip("/").rsplit("/", 1)[-1].removesuffix(".git")
      if url not in seen:
        seen.add(url)
        req = (
            f'exact: "{dep["exact"]}"'
            if dep.get("exact")
            else f'from: "{dep.get("from", "1.0.0")}"'
        )
        deps.append(f'        .package(url: "{url}", {req}),  // {p.name}')
      product = dep.get("product") or identity
      products.append(
          f'                .product(name: "{product}", package: "{identity}"),'
      )
  dep_block = "\n".join(deps)
  product_block = "\n".join(products)
  app_product_kind = "executable" if platform == "macos" else "library"
  app_target_kind = "executableTarget" if platform == "macos" else "target"
  sdk_products = ""
  sdk_targets = ""
  if include_sdk_targets:
    sdk_products = (
        ',\n        .library(name: "AetherUXSdk", targets: ["AetherUXSdk"]),\n'
        '        .library(name: "aether_client_core_shared", targets:'
        ' ["aether_client_core_shared"])'
    )
    sdk_targets = f"""        .target(
            name: "aether_client_core_sharedFFI",
            path: "SDK/aether_client_core_sharedFFI",
            publicHeadersPath: "include"
        ),
        .target(
            name: "aether_client_core_shared",
            dependencies: ["aether_client_core_sharedFFI"],
            path: "SDK/aether_client_core_shared",
            linkerSettings: [
                .unsafeFlags(["-LFrameworks", "-l{core_lib_name}"])
            ]
        ),
        .target(
            name: "AetherUXSdk",
            dependencies: ["aether_client_core_shared"],
            path: "SDK/AetherUXSdk"
        ),
"""
  return f"""// swift-tools-version: 5.9
// Auto-generated by the Aether build from aether.lock.json. DO NOT EDIT.
import PackageDescription

let package = Package(
    name: "{target_name}",
    platforms: [.iOS("18.0"), .macOS("15.0")],
    products: [
        .{app_product_kind}(name: "{target_name}", targets: ["{target_name}"]){sdk_products}
    ],
    dependencies: [
{dep_block}
    ],
    targets: [
{sdk_targets}        .{app_target_kind}(
            name: "{target_name}",
            dependencies: [
{product_block}
            ],
            path: "Sources"
        )
    ]
)
"""


def blocks_untrusted_routes(pkg: Package) -> bool:
  """Whether `pkg` blocks untrusted routes wholesale (renders fallback)."""
  return pkg.untrusted_blocked


def web_plugin_needs(packages: list[Package]) -> dict[str, list[str]]:
  """The web runtime plugins that packages need, each with who needs it."""
  needs: dict[str, list[str]] = {}
  for p in packages:
    if p.implements("web"):
      for plugin in p.web_plugins():
        needs.setdefault(plugin, []).append(p.name)
  return {plugin: sorted(set(needs[plugin])) for plugin in sorted(needs)}


def stamp_data(
    packages: list[Package], platform: str, client_version: str
) -> dict[str, Any]:
  """The `native_views.json` a client build embeds (diagnostics + client version).

  `untrusted_blocked` lists the components whose package blocks untrusted
  routes; `policies` carries capability definitions and untrusted grants for
  capability-governed packages.
  """
  linked = [p for p in packages if p.implements(platform)]
  out: dict[str, Any] = {
      "client_version": client_version,
      "contract": SDK_CONTRACT,
      "packages": {p.name: p.version for p in linked},
      "untrusted_blocked": sorted(
          p.component for p in linked if blocks_untrusted_routes(p)
      ),
  }
  children_components = sorted(
      p.component for p in linked if bool(p.manifest.get("children"))
  )
  if children_components:
    out["children_components"] = children_components
  policies = {
      p.component: p.policy_metadata()
      for p in linked
      if p.has_capability_policy()
  }
  if policies:
    out["policies"] = policies
  host_fns: dict[str, dict[str, Any]] = {}
  for p in linked:
    for fn_id, spec in sorted(p.host_functions().items()):
      plats = spec.get("platforms")
      if isinstance(plats, list) and platform not in plats:
        continue
      meta: dict[str, Any] = {
          "package": p.name,
          "allowUntrusted": bool(spec.get("allowUntrusted", False)),
      }
      if spec.get("capability"):
        meta["capability"] = spec["capability"]
      host_fns[fn_id] = meta
  if host_fns:
    out["host_functions"] = host_fns
  if platform == "web":
    hf_scripts: list[str] = []
    seen_scripts: set[str] = set()
    for p in linked:
      web_hf = p.web_host_functions()
      if not web_hf:
        continue
      rel = os.path.relpath(web_hf, p.root).replace(os.sep, "/")
      url = f"/native_views/{p.component}/{rel}"
      if url not in seen_scripts:
        seen_scripts.add(url)
        hf_scripts.append(url)
    if hf_scripts:
      out["host_functions_scripts"] = hf_scripts
    plugins = web_plugin_needs(linked)
    if plugins:
      # Read by the bundler, which adds them to the app's web runtime.
      out["web_plugins"] = plugins
  return out


# ---------------------------------------------------------------------------
# TypeScript declarations
# ---------------------------------------------------------------------------

DECLARATIONS_NAME = "aether_native_views.d.ts"
APP_DECLARATIONS_NAME = "aether_app.d.ts"

# A static JSX attribute is text, which the compiler reads as the declared
# type (`zoom="14"`), so numbers and booleans also accept their spelling.
_TS_SCALARS = {
    "string": "string",
    "number": "number | `${number}`",
    "integer": "number | `${number}`",
    "boolean": "boolean | 'true' | 'false'",
    "image": "string",
    "object": "Record<string, unknown>",
    "any": "unknown",
}


_TS_EVENT_FIELDS = {
    "string": "string",
    "number": "number",
    "integer": "number",
    "boolean": "boolean",
}


def _ts_doc(text: str, indent: str) -> str:
  text = text.replace("*/", "* /").strip()
  return f"{indent}/** {text} */\n" if text else ""


def _ts_type_name(comp: str, tname: str) -> str:
  return tname if tname.startswith(comp) else f"{comp}{tname}"


def _ts_type(spec: dict[str, Any], comp: str, types: dict[str, Any]) -> str:
  ptype = spec.get("type")
  if ptype == "enum":
    return " | ".join(json.dumps(v) for v in spec.get("values", [])) or "string"
  if ptype == "list":
    items = spec.get("items", "any")
    inner = (
        _ts_type_name(comp, items)
        if items in types
        else _TS_SCALARS.get(items, "unknown")
    )
    return f"Array<{inner}>"
  return _TS_SCALARS.get(str(ptype), "unknown")


_TS_HOST_SCALARS = {
    "string": "string",
    "number": "number",
    "integer": "number",
    "boolean": "boolean",
    "object": "Record<string, unknown>",
    "array": "unknown[]",
    "list": "unknown[]",
    "void": "void",
    "null": "null",
    "any": "unknown",
    "unknown": "unknown",
}


def _ts_host_value_type(spec: Any, comp: str, types: dict[str, Any]) -> str:
  if isinstance(spec, str):
    if spec in types:
      return _ts_type_name(comp, spec)
    return _TS_HOST_SCALARS.get(spec, "unknown")
  if not isinstance(spec, dict):
    return "unknown"
  ptype = spec.get("type")
  if ptype == "enum" and isinstance(spec.get("values"), list):
    return " | ".join(json.dumps(v) for v in spec["values"]) or "string"
  if ptype in ("list", "array"):
    inner = _ts_host_value_type(spec.get("items", "unknown"), comp, types)
    return f"Array<{inner}>"
  if ptype == "object" and isinstance(spec.get("properties"), dict):
    req = set(spec.get("required") or []) if isinstance(spec.get("required"), list) else set()
    parts = [
        f"{json.dumps(k)}{'' if k in req else '?'}: {_ts_host_value_type(v, comp, types)}"
        for k, v in sorted(spec["properties"].items())
    ]
    return "{" + "; ".join(parts) + "}"
  if isinstance(ptype, str):
    if ptype in types:
      return _ts_type_name(comp, ptype)
    return _TS_HOST_SCALARS.get(ptype, "unknown")
  parts = [
      f"{json.dumps(k)}?: {_ts_host_value_type(v, comp, types)}"
      for k, v in sorted(spec.items())
  ]
  return "{" + "; ".join(parts) + "}" if parts else "Record<string, unknown>"


def _package_ts_body_lines(
    p: Package, indent: str = "", *, include_default_export: bool = True
) -> list[str]:
  """Builds TypeScript interface and component declarations for one package."""
  types = p.manifest.get("types") or {}
  comp = p.component
  if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", comp):
    return []
  lines: list[str] = []
  inner = indent + "  "
  for tname, fields in sorted(types.items()):
    full_tname = _ts_type_name(comp, tname)
    lines.append(f"{indent}export interface {full_tname} {{")
    for fname, fspec in sorted(fields.items()):
      f_opt = "" if bool(fspec.get("required")) else "?"
      lines.append(
          _ts_doc(fspec.get("doc", ""), inner)
          + f"{inner}{json.dumps(fname)}{f_opt}:"
          f" {_ts_type(fspec, comp, types)};"
      )
    lines.append(f"{indent}}}")
  lines.append(f"{indent}export interface {comp}Props {{")
  for pname, spec in sorted((p.manifest.get("props") or {}).items()):
    doc = spec.get("doc", "")
    if spec.get("platforms"):
      doc = (doc + f" ({', '.join(spec['platforms'])} only)").strip()
    opt = "" if bool(spec.get("required")) else "?"
    lines.append(
        _ts_doc(doc, inner)
        + f"{inner}{json.dumps(pname)}{opt}: {_ts_type(spec, comp, types)};"
    )
  for ename, fields in sorted((p.manifest.get("events") or {}).items()):
    payload = "; ".join(
        f"{json.dumps(k)}: {_TS_EVENT_FIELDS.get(v, 'unknown')}"
        for k, v in sorted(fields.items())
    )
    lines.append(
        f"{inner}{json.dumps(ename)}?: (event: {{{payload}}}) => void;"
    )
  manifest_props = p.manifest.get("props") or {}
  lines.append(f"{inner}id?: string;")
  if "width" not in manifest_props:
    lines.append(f"{inner}width?: number | string;")
  if "height" not in manifest_props:
    lines.append(f"{inner}height?: number | string;")
  lines.append(f"{inner}style?: Record<string, unknown>;")
  lines.append(f"{inner}className?: string;")
  lines.append(
      f"{inner}/** Rendered while loading, on error, or where the view isn't"
      " available. */"
  )
  lines.append(f"{inner}fallback?: unknown;")
  if bool(p.manifest.get("children")):
    lines.append(
        f"{inner}/** Authored child Aether nodes rendered by this container"
        " native view (contract 4). */"
    )
    lines.append(f"{inner}children?: unknown;")
  else:
    lines.append(
        f"{inner}/** Native views take no children; pass `fallback` instead."
        " */"
    )
    lines.append(f"{inner}children?: never;")
  if "props" not in p.manifest:
    lines.append(f"{inner}[prop: string]: unknown;")
  lines.append(f"{indent}}}")
  comp_doc = (
      f"{p.name}@{p.version}. {p.manifest.get('description', '')}".strip()
  )
  if not blocks_untrusted_routes(p):
    comp_doc = f"{comp_doc} (allowed on untrusted routes)".strip()
  lines.append(
      _ts_doc(comp_doc, indent)
      + f"{indent}export function {comp}(props: {comp}Props): JSX.Element;"
  )
  host_fns = p.host_functions()
  if host_fns:
    lines.append(f"{indent}export interface {comp}HostFunctions {{")
    for fn_id, spec in sorted(host_fns.items()):
      doc_parts = []
      if spec.get("description"):
        doc_parts.append(str(spec["description"]).strip())
      if spec.get("platforms"):
        doc_parts.append(f"Platforms: {', '.join(spec['platforms'])}.")
      if spec.get("capability"):
        doc_parts.append(f"Requires capability: {spec['capability']}.")
      if not spec.get("allowUntrusted", False):
        doc_parts.append("Trusted routes only.")
      params = spec.get("params")
      if isinstance(params, dict) and params:
        p_fields = []
        for pk, pv in sorted(params.items()):
          is_req = isinstance(pv, dict) and bool(pv.get("required"))
          p_fields.append(
              f"{json.dumps(pk)}{'' if is_req else '?'}:"
              f" {_ts_host_value_type(pv, comp, types)}"
          )
        params_ts = "{" + "; ".join(p_fields) + "}"
      else:
        params_ts = "Record<string, never>"
      ret_ts = (
          _ts_host_value_type(spec["returns"], comp, types)
          if "returns" in spec
          else "unknown"
      )
      lines.append(
          _ts_doc(" ".join(doc_parts), inner)
          + f"{inner}{json.dumps(fn_id)}: {{params: {params_ts}; returns:"
          f" {ret_ts}}};"
      )
    lines.append(f"{indent}}}")
    lines.append(
        f"{indent}export type {comp}HostFunctionId = keyof"
        f" {comp}HostFunctions;"
    )
  if include_default_export:
    lines.append(f"{indent}export default {comp};")
  lines.extend(_module_types_lines(p, indent))
  return lines


def local_package_index_dts(
    pkg: Package, *, include_header: bool = True
) -> str:
  """`<pkg.root>/index.d.ts` for a local `src/native_views/<View>/` package."""
  out: list[str] = []
  if include_header:
    out.extend([
        _GENERATED_HEADER,
        (
            f"// Typed JSX for local native view package {pkg.name}"
            " (native_views/README.md)."
        ),
        "",
    ])
  out.extend(_package_ts_body_lines(pkg, indent=""))
  return "\n".join(line for line in out if line is not None) + "\n"


def typescript_declarations(
    packages: list[Package],
    *,
    include_header: bool = True,
    include_local_namespace: bool = False,
) -> str:
  """`aether_native_views.d.ts`: typed JSX modules for configured packages.

  Each packaged native view (`@aether/lottie`, `@aether/maps`, `@scope/pkg`) is
  declared under its own module specifier (`import { Lottie } from
  '@aether/lottie'`),
  never on `'aetherux'` or `'aether'`. Local folders under `src/native_views/`
  are imported by relative/project path and typed via `<folder>/index.d.ts`
  (`local_package_index_dts`).

  Args:
    packages: Resolved native view packages to generate declarations for.
    include_header: Whether to prepend the auto-generated file header.
    include_local_namespace: When True (used for single-file
      `dist/aether_app.d.ts`), also emits `declare namespace LocalNativeViews`
      with local prop contracts without creating ambient module aliases.

  Returns:
    The generated TypeScript declaration contents.
  """
  out: list[str] = []
  if include_header:
    out.extend([
        _GENERATED_HEADER,
        (
            "// Typed JSX for the app's native view packages"
            " (native_views/README.md)."
        ),
        "",
    ])
  first_block = True
  for p in packages:
    comp = p.component
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", comp):
      continue
    if p.name.startswith("local/"):
      rel_path = str((p.source or {}).get("path") or f"src/native_views/{comp}")
      rel_clean = rel_path.replace("\\", "/").lstrip("./")
      if not first_block:
        out.append("")
      first_block = False
      out.append(
          f"// Local native view {p.name}@{p.version}: import {{{comp}}} from"
          f" '../native_views/{comp}' (declared in {rel_clean}/index.d.ts)."
      )
      if include_local_namespace:
        local_lines = _package_ts_body_lines(
            p, indent="  ", include_default_export=False
        )
        if local_lines:
          out.append("declare namespace LocalNativeViews {")
          out.extend(local_lines)
          out.append("}")
      continue
    body_lines = _package_ts_body_lines(p, indent="  ")
    if not body_lines:
      continue
    if not first_block:
      out.append("")
    first_block = False
    out.append(f"declare module {json.dumps(p.name)} {{")
    out.extend(body_lines)
    out.append("}")
  return "\n".join(line for line in out if line is not None) + "\n"


def write_declarations(app_dir: str, packages: list[Package]) -> str:
  """Writes `aether_native_views.d.ts` and local `<View>/index.d.ts` files."""
  path = os.path.join(app_dir, DECLARATIONS_NAME)
  text = typescript_declarations(packages)
  existing = None
  if os.path.exists(path):
    with open(path, "r", encoding="utf-8") as f:
      existing = f.read()
  if existing != text:
    with open(path, "w", encoding="utf-8") as f:
      f.write(text)
  for p in packages:
    if not p.name.startswith("local/") or not os.path.isdir(p.root):
      continue
    index_dts_path = os.path.join(p.root, "index.d.ts")
    local_existing = None
    if os.path.exists(index_dts_path):
      with open(index_dts_path, "r", encoding="utf-8") as f:
        local_existing = f.read()
      if not local_existing.startswith(_GENERATED_HEADER):
        # Preserve hand-authored `index.d.ts` files.
        continue
    local_text = local_package_index_dts(p)
    if local_existing != local_text and os.access(p.root, os.W_OK):
      with open(index_dts_path, "w", encoding="utf-8") as f:
        f.write(local_text)
  return path


_LLM_CORE_DECLARATIONS = """\
declare module 'aether' {
  export type ComponentVariant =
    | 'primary'
    | 'secondary'
    | 'outline'
    | 'ghost'
    | 'destructive';
  export type ComponentSize = 'xs' | 'sm' | 'md' | 'lg' | 'xl';

  export interface BoxProps {
    id?: string;
    style?: Record<string, any>;
    className?: string;
    onClick?: (e?: any) => void;
    onVisible?: () => void;
    onHidden?: () => void;
    children?: any;
    [key: string]: any;
  }

  export interface StackProps extends BoxProps {
    direction?: 'row' | 'column' | 'horizontal' | 'vertical';
    gap?: number | string;
    align?: 'start' | 'center' | 'end' | 'stretch';
    justify?: 'start' | 'center' | 'end' | 'between' | 'around';
    wrap?: boolean | 'wrap' | 'nowrap';
  }

  export interface TextProps extends BoxProps {
    /** Prefer passing text as children: <Text>content</Text> */
    color?: string;
    size?: number;
    fontSize?: number;
    weight?: 'normal' | 'medium' | 'semibold' | 'bold';
    alignment?: 'left' | 'center' | 'right' | 'justify' | 'start' | 'end';
    textAlign?: 'left' | 'center' | 'right' | 'justify' | 'start' | 'end';
    maxLines?: number;
    a11yHeadingLevel?: number;
  }

  export interface ImageProps extends BoxProps {
    src?: string;
    alt?: string;
    width?: number | string;
    height?: number | string;
    contentMode?: 'cover' | 'contain' | 'fill' | 'none' | 'scale-down';
    priority?: boolean;
    zoomable?: boolean;
    placeholder?: string;
  }

  export interface ButtonProps extends BoxProps {
    variant?: ComponentVariant;
    size?: ComponentSize;
    disabled?: boolean;
    type?: 'button' | 'submit' | 'reset';
  }

  export interface BadgeProps extends BoxProps {
    variant?: 'primary' | 'secondary' | 'outline' | 'destructive';
    size?: 'sm' | 'md';
    value?: string | number;
  }

  export interface ChipProps extends BoxProps {
    variant?:
      | 'assist'
      | 'filter'
      | 'input'
      | 'suggestion'
      | 'outline'
      | 'secondary';
    size?: 'sm' | 'md';
    selected?: boolean;
  }

  export interface InputProps extends BoxProps {
    value?: any;
    defaultValue?: any;
    placeholder?: string;
    variant?: 'outline' | 'secondary' | 'ghost';
    size?: ComponentSize;
    type?: 'text' | 'number' | 'password' | 'email' | 'search';
    multiline?: boolean;
    onChange?: (e: {target: {value: string}; value: string}) => void;
    onInput?: (e: {target: {value: string}; value: string}) => void;
  }

  export interface CheckboxProps extends BoxProps {
    checked?: boolean;
    disabled?: boolean;
    label?: string;
    onChange?: (e: {checked: boolean; value: boolean}) => void;
  }

  export interface SwitchProps extends CheckboxProps {}

  export interface SliderProps extends BoxProps {
    value?: number;
    min?: number;
    max?: number;
    step?: number;
    disabled?: boolean;
    onChange?: (e: {value: number}) => void;
  }

  export interface PickerOption {
    label: string;
    value: string;
  }

  export interface PickerProps extends BoxProps {
    value?: string | string[];
    options?: PickerOption[];
    multiple?: boolean;
    placeholder?: string;
    onChange?: (e: {value: any}) => void;
  }

  export interface SegmentedControlProps extends PickerProps {}

  export interface DatePickerProps extends BoxProps {
    value?: string;
    min?: string;
    max?: string;
    mode?: 'date' | 'time' | 'datetime';
    onChange?: (e: {value: string}) => void;
  }

  export interface ProgressProps extends BoxProps {
    value?: number;
    max?: number;
  }

  export interface DialogProps extends BoxProps {
    open?: boolean;
    modal?: boolean;
    backdropBlur?: boolean;
    dismissible?: boolean;
    size?: ComponentSize;
    onClose?: () => void;
  }

  export interface ScreenProps extends BoxProps {
    title?: string;
    description?: string;
    mode?: 'screen' | 'fragment';
    offline?: 'none' | 'lazy' | 'eager';
  }

  export interface LinkProps extends BoxProps {
    href?: string;
    to?: string;
    prefetch?: 'eager' | 'hover' | 'none';
    replace?: boolean;
    transition?: 'slide-left' | 'slide-right' | 'fade' | 'zoom' | 'none';
  }

  export interface ScrollViewProps extends BoxProps {
    horizontal?: boolean;
  }

  export interface DividerProps extends BoxProps {
    orientation?: 'horizontal' | 'vertical';
  }

  export interface VideoProps extends BoxProps {
    src?: string;
    poster?: string;
    controls?: boolean;
    autoPlay?: boolean;
    loop?: boolean;
    muted?: boolean;
    playsInline?: boolean;
    objectFit?: 'contain' | 'cover' | 'fill' | 'none' | 'scale-down';
    pip?: 'none' | 'manual' | 'auto';
  }

  export interface AudioProps extends BoxProps {
    src?: string;
    controls?: boolean;
    autoPlay?: boolean;
    loop?: boolean;
    muted?: boolean;
  }

  export interface TransProps {
    i18nKey: string;
    ns?: string;
    defaults?: string;
    values?: Record<string, unknown>;
    components?: Record<string, unknown>;
    count?: number;
  }

  export interface UINodeHandle {
    readonly id: string;
    focus(options?: {selectAll?: boolean}): void;
    blur(): void;
    scrollIntoView(options?: {behavior?: 'smooth' | 'auto'}): void;
    scrollTo(options: {left?: number; top?: number}): void;
  }

  export interface MediaController {
    play(): void;
    pause(): void;
    togglePlay(): void;
    stop(): void;
    seek(seconds: number): void;
    setMuted(muted: boolean): void;
    setVolume(volume: number): void;
  }

  export interface DialogController {
    open(): void;
    showModal(): void;
    close(): void;
  }

  export interface RouterInstance {
    push(
      route: string,
      options?: {replace?: boolean; transition?: string},
    ): void;
    replace(route: string, options?: {transition?: string}): void;
    back(): void;
  }

  export interface ThemeContextValue {
    theme: 'light' | 'dark' | string;
    colorScheme: 'light' | 'dark' | string;
    setTheme(theme: 'light' | 'dark' | string): void;
  }

  export interface AuthAccount {
    readonly id: string;
    readonly displayName: string;
    readonly email?: string | null;
    readonly avatarUrl?: string | null;
  }

  export interface AuthContextValue {
    readonly status: 'signed_in' | 'signed_out' | 'unknown';
    readonly account: AuthAccount | null;
    signIn(options?: {hint?: string; loginHint?: string}): Promise<void>;
    signOut(): Promise<void>;
  }

  export interface AetherI18n {
    readonly language: string;
    dir(lng?: string): 'ltr' | 'rtl';
    t(key: string, options?: Record<string, any> | string | null): string;
    changeLanguage(lng?: string | null): Promise<void>;
  }

  export interface NumberFormatOptions {
    style?: 'decimal' | 'currency' | 'percent' | 'unit' | 'compact' | string;
    currency?: string;
    unit?: string;
    minimumFractionDigits?: number;
    maximumFractionDigits?: number;
    locale?: string;
  }

  export type HapticType =
    | 'light'
    | 'medium'
    | 'heavy'
    | 'selection'
    | 'success'
    | 'warning'
    | 'error';

  export interface AetherGlobal {
    readonly sys: {
      readonly platform: string;
      readonly theme: 'light' | 'dark' | string;
      readonly viewportWidth: number;
      readonly viewportHeight: number;
      readonly locale?: string;
      readonly dir?: 'ltr' | 'rtl' | string;
    };
    readonly router: RouterInstance;
    readonly i18n: AetherI18n;
    readonly auth: AuthContextValue;
    haptics(type?: HapticType): void;
    readonly clipboard: {
      writeText(text: string): Promise<void>;
      readText(): Promise<string>;
    };
    share(opts: {title?: string; text?: string; url?: string}): Promise<void>;
    readonly dialog: {
      show(
        title: string,
        message: string,
        buttons?: Array<{text?: string; onPress?: () => void}>,
      ): void;
      alert?(title: string, message: string): Promise<void>;
      confirm?(title: string, message: string): Promise<boolean>;
    };
    readonly camera: {
      scanQrCode(opts?: Record<string, any>): Promise<string>;
      capturePhoto(opts?: Record<string, any>): Promise<string>;
      pickImage(opts?: Record<string, any>): Promise<string>;
    };
    focus(nodeId: string, options?: {selectAll?: boolean}): void;
    blur(nodeId: string): void;
    scrollToItem(
      containerId: string,
      index: number,
      options?: {align?: string; animated?: boolean},
    ): void;
  }
}

declare module 'aetherux' {
  export * from 'aether';
}

declare global {
  import type * as AetherTypes from 'aether';
  export type AetherGlobal = AetherTypes.AetherGlobal;
  export type Setter<T> = (newValue: T | ((prev: T) => T)) => void;
  export interface QueryState {
    loading: boolean;
    error: any;
    refetch: () => void;
    mutate?: any;
    hasMore?: boolean;
    fetchNextPage?: () => void;
  }

  export const Aether: AetherGlobal;
  export const sys: AetherGlobal['sys'];
  export const router: AetherTypes.RouterInstance;
  export const i18n: AetherTypes.AetherI18n;
  export const tokens: Record<string, any>;

  export function useState<T>(initialValue: T | (() => T)): [T, Setter<T>];
  export function useRef<T = AetherTypes.UINodeHandle>(
    initialValue?: T | null,
  ): {current: T};
  export function useMedia(query: string): boolean;
  export function useVideo(nodeId: string): AetherTypes.MediaController;
  export function useAudio(nodeId: string): AetherTypes.MediaController;
  export function useDialog(nodeId: string): AetherTypes.DialogController;
  export function useMemo<T>(factory: () => T, deps?: readonly any[]): T;
  export function useCallback<T extends (...args: any[]) => any>(
    callback: T,
    deps?: readonly any[],
  ): T;
  export function useEffect(
    effect: () => void | (() => void),
    deps?: readonly [] | readonly any[],
  ): void;
  export function useRouter(): AetherTypes.RouterInstance;
  export function useStorage<T>(key: string, initialValue: T): [T, Setter<T>];
  export function useStorage<T>(initialValue: T): [T, Setter<T>];
  export function useSession<T>(key: string, initialValue: T): [T, Setter<T>];
  export function useSession<T>(initialValue: T): [T, Setter<T>];
  export function clearStorage(): void;
  export function clearSession(): void;
  export function useId(): string;
  export function useTheme(
    defaultTheme?: 'light' | 'dark' | string,
  ): AetherTypes.ThemeContextValue & string;
  export function useColorScheme(): 'light' | 'dark' | string;
  export function useAuth(): AetherTypes.AuthContextValue;
  export function useNotifications(): AetherTypes.NotificationsContextValue;
  export function useQuery<T = any>(
    id: string,
    urlOrOptions?: string | Record<string, any>,
    options?: Record<string, any>,
  ): [T, QueryState];
  export function useEntity<
    T extends Record<string, any> = Record<string, any>,
  >(
    entityType: string,
    id: string,
  ): [
    (T & {readonly version: number}) | null,
    (fields: Partial<T>, options?: {rollbackId?: string}) => void,
    (options?: {rollbackId?: string}) => void,
  ];
  export function useEntitySet(
    setId: string,
    options: {entityType: string; fetchUrl?: string; [option: string]: any},
  ): [any[], QueryState];
  export function useTranslation(
    ns?: string | string[],
    options?: {keyPrefix?: string},
  ): {
    t: AetherTypes.AetherI18n['t'];
    i18n: AetherTypes.AetherI18n;
    ready: boolean;
  };

  export function formatDateTime(
    ts?: number | string | Date | null,
    presetOrOptions?: string | Record<string, any>,
  ): string;
  export function formatRelativeTime(
    value: number | string | null | undefined,
    unit: string,
    options?: Record<string, any> | string,
  ): string;
  export function formatList(
    items: ReadonlyArray<unknown> | string | null | undefined,
    options?: Record<string, any> | string,
  ): string;
  export function formatNumber(
    value: number | string | boolean | null | undefined,
    options?: string | AetherTypes.NumberFormatOptions | null,
  ): string;
  export function formatMessage(
    key: string,
    params?: Record<string, any> | string | null,
  ): string;
  export function toFixed(
    value: number | string | boolean | null | undefined,
    digits?: number,
  ): string;
  export function now(): number;

  namespace JSX {
    interface Element {}
    interface IntrinsicElements {
      Box: AetherTypes.BoxProps;
      Stack: AetherTypes.StackProps;
      HStack: AetherTypes.StackProps;
      VStack: AetherTypes.StackProps;
      Card: AetherTypes.BoxProps;
      ScrollView: AetherTypes.ScrollViewProps;
      Spacer: AetherTypes.BoxProps;
      Divider: AetherTypes.DividerProps;
      Text: AetherTypes.TextProps;
      Image: AetherTypes.ImageProps;
      Button: AetherTypes.ButtonProps;
      Badge: AetherTypes.BadgeProps;
      Chip: AetherTypes.ChipProps;
      Input: AetherTypes.InputProps;
      Checkbox: AetherTypes.CheckboxProps;
      Switch: AetherTypes.SwitchProps;
      Slider: AetherTypes.SliderProps;
      Picker: AetherTypes.PickerProps;
      SegmentedControl: AetherTypes.SegmentedControlProps;
      DatePicker: AetherTypes.DatePickerProps;
      Progress: AetherTypes.ProgressProps;
      Video: AetherTypes.VideoProps;
      Audio: AetherTypes.AudioProps;
      Screen: AetherTypes.ScreenProps;
      Link: AetherTypes.LinkProps;
      Dialog: AetherTypes.DialogProps;
      Drawer: AetherTypes.DialogProps;
      Trans: AetherTypes.TransProps;
      [elemName: string]: any;
    }
  }
}"""


def app_typescript_declarations(packages: list[Package]) -> str:
  """Builds `aether_app.d.ts`: compact LLM-optimized Aether + native views.

  Emits a deduplicated, token-efficient TypeScript & JSX declaration contract
  in `dist/aether_app.d.ts` covering standard Aether primitives, reactive
  hooks, ambient globals, and the application's resolved `native_views`.

  Args:
    packages: Resolved native view packages for the application.

  Returns:
    The combined `aether_app.d.ts` file contents.
  """
  sections: list[str] = [
      _GENERATED_HEADER,
      (
          "// Compact TypeScript & JSX contract for this Aether application"
          " (standard primitives, ambient hooks/globals, and configured"
          " native_views)."
      ),
      "",
      _LLM_CORE_DECLARATIONS,
  ]
  if packages:
    sections.append("")
    sections.append(
        "// --- Application Native Views (aether_native_views.d.ts) ---"
    )
    sections.append(
        typescript_declarations(
            packages, include_header=False, include_local_namespace=True
        ).rstrip()
    )
  return "\n".join(sections) + "\n"


def write_app_declarations(dist_dir: str, packages: list[Package]) -> str:
  """Writes `<dist_dir>/aether_app.d.ts` and returns its path."""
  os.makedirs(dist_dir, exist_ok=True)
  out_path = os.path.join(dist_dir, APP_DECLARATIONS_NAME)
  text = app_typescript_declarations(packages)
  existing = None
  if os.path.exists(out_path):
    with open(out_path, "r", encoding="utf-8") as f:
      existing = f.read()
  if existing != text:
    if os.path.exists(out_path):
      os.chmod(out_path, 0o644)
    with open(out_path, "w", encoding="utf-8") as f:
      f.write(text)
    os.chmod(out_path, 0o644)
  return out_path


# ---------------------------------------------------------------------------
# Kotlin DSL declarations
# ---------------------------------------------------------------------------

KOTLIN_DECLARATIONS_NAME = "aether_native_views.kt"

_KT_SCALARS = {
    "string": "String",
    "number": "Number",
    "integer": "Int",
    "boolean": "Boolean",
    "image": "String",
    "object": "Map<String, Any?>",
    "any": "Any",
}


def _kt_type(spec: dict[str, Any], comp: str, types: dict[str, Any]) -> str:
  """Returns the Kotlin type name for a manifest prop or sub-object field."""
  ptype = spec.get("type")
  if ptype == "enum":
    return "String"
  if ptype == "list":
    items = spec.get("items", "any")
    inner = (
        _ts_type_name(comp, items)
        if items in types
        else _KT_SCALARS.get(items, "Any")
    )
    return f"List<{inner}>"
  return _KT_SCALARS.get(str(ptype), "Any")


def kotlin_declarations(
    packages: list[Package], package_name: str = "com.google.aetherux"
) -> str:
  """Generates `aether_native_views.kt` typed Kotlin DSL wrappers for packages.

  Each package's component is emitted as a `@Composable @AetherNativeView`
  function in `com.google.aetherux` so Kotlin routes can call `Lottie(...)`,
  `NativeMapView(...)`, etc. with IDE autocomplete and compile-time prop
  checking (native_views/README.md §2). The K2 FIR lowerer recognizes
  `@AetherNativeView` (and manifest-backed components) and lowers the call
  directly to `NODE_TYPE_NATIVE_VIEW` without inlining the stub body.

  Args:
    packages: Resolved native view packages to generate Kotlin declarations for.
    package_name: Target Kotlin package name for generated declarations.

  Returns:
    The generated Kotlin source file contents.
  """
  out = [
      _GENERATED_HEADER,
      (
          "// Typed Kotlin DSL for the app's native view packages"
          " (native_views/README.md)."
      ),
      '@file:Suppress("UNUSED_PARAMETER", "PackageName")',
      "",
      f"package {package_name}",
      "",
  ]
  for p in packages:
    types = p.manifest.get("types") or {}
    comp = p.component
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", comp):
      continue
    for tname, fields in sorted(types.items()):
      cls_name = _ts_type_name(comp, tname)
      out.append(f"data class {cls_name}(")
      for fname, fspec in sorted(fields.items()):
        out.append(
            _ts_doc(fspec.get("doc", ""), "  ")
            + f"  val {fname}: {_kt_type(fspec, comp, types)}? = null,"
        )
      out.append(")")
      out.append("")
    if p.manifest.get("description") or p.name:
      out.append(
          _ts_doc(
              f"{p.name}@{p.version}. {p.manifest.get('description', '')}", ""
          ).rstrip("\n")
      )
    out.append("@Composable")
    out.append(f'@AetherNativeView("{comp}")')
    out.append(f"fun {comp}(")
    out.append("  id: String? = null,")
    for pname, spec in sorted((p.manifest.get("props") or {}).items()):
      doc = spec.get("doc", "")
      if spec.get("platforms"):
        doc = (doc + f" ({', '.join(spec['platforms'])} only)").strip()
      if spec.get("type") == "enum" and spec.get("values"):
        vals = ", ".join(json.dumps(v) for v in spec["values"])
        doc = (f"{doc} (values: {vals})" if doc else f"Values: {vals}").strip()
      out.append(
          _ts_doc(doc, "  ")
          + f"  {pname}: {_kt_type(spec, comp, types)}? = null,"
      )
    for ename in sorted((p.manifest.get("events") or {}).keys()):
      out.append(f"  {ename}: (() -> Unit)? = null,")
    out.append("  width: Any? = null,")
    out.append("  height: Any? = null,")
    out.append("  style: Any? = null,")
    out.append("  modifier: Modifier = Modifier,")
    out.append("  content: (@Composable () -> Unit)? = null,")
    out.append("): AetherNode {")
    out.append(f'  val node = AetherNode("{comp}")')
    out.append("  node.applyModifier(modifier)")
    out.append("  content?.invoke()")
    out.append("  return node")
    out.append("}")
    out.append("")
  return "\n".join(line for line in out if line is not None).rstrip() + "\n"


def write_kotlin_declarations(app_dir: str, packages: list[Package]) -> str:
  path = os.path.join(app_dir, KOTLIN_DECLARATIONS_NAME)
  text = kotlin_declarations(packages)
  existing = None
  if os.path.exists(path):
    with open(path, "r", encoding="utf-8") as f:
      existing = f.read()
  if existing != text:
    with open(path, "w", encoding="utf-8") as f:
      f.write(text)
  return path


# ---------------------------------------------------------------------------
# A2UI v1.0 Custom Component Catalog (dist/a2ui/catalog.json)
# ---------------------------------------------------------------------------

A2UI_CATALOG_ID = "/dist/a2ui/catalog.json"
A2UI_CATALOG_REL_PATH = os.path.join("a2ui", "catalog.json")
A2UI_BASIC_CATALOG_ID = (
    "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json"
)
# Top-level `x-aether-generator` marker. The Rust compiler's fallback writer
# (`aether_a2ui_compiler::refresh_native_views_catalog`) never overwrites a
# catalog carrying this marker, since only this module resolves git / npm
# packages.
A2UI_CATALOG_GENERATOR = "native_view_packages"


def _a2ui_prop_schema(spec: dict[str, Any]) -> dict[str, Any]:
  """Maps a native view manifest prop entry to an A2UI v1.0 JSON Schema prop."""
  ptype = spec.get("type", "any")
  if ptype == "enum":
    vals = spec.get("values") or []
    base: dict[str, Any] = (
        {"type": "string", "enum": list(vals)} if vals else {"type": "string"}
    )
  elif ptype in ("string", "image"):
    base = {"type": "string"}
  elif ptype == "number":
    base = {"type": "number"}
  elif ptype == "integer":
    base = {"type": "integer"}
  elif ptype == "boolean":
    base = {"type": "boolean"}
  elif ptype == "list":
    base = {"type": "array"}
  elif ptype == "object":
    base = {"type": "object"}
  else:
    base = {}

  out: dict[str, Any] = {}
  if spec.get("doc"):
    out["description"] = spec["doc"]
  if base:
    out["anyOf"] = [base, {"$ref": "#/$defs/DataBinding"}]
  return out


def a2ui_catalog_data(packages: list[Package]) -> dict[str, Any]:
  """Builds the spec-compliant A2UI v1.0 `catalog.json` for `packages`."""
  components: dict[str, Any] = {}
  for pkg in sorted(packages, key=lambda p: p.component):
    props_schema: dict[str, Any] = {
        "id": {"type": "string"},
        "component": {"const": pkg.component},
        "weight": {"type": "number"},
        "accessibility": {"type": "object"},
        "child": {"type": "string"},
        "children": {
            "anyOf": [
                {"type": "array", "items": {"type": "string"}},
                {"type": "object"},
            ]
        },
        "action": {"$ref": "#/$defs/Action"},
    }
    required = ["id", "component"]
    for pname, spec in sorted((pkg.manifest.get("props") or {}).items()):
      if not isinstance(spec, dict):
        continue
      props_schema[pname] = _a2ui_prop_schema(spec)
      if bool(spec.get("required")):
        required.append(pname)
    for ename in sorted((pkg.manifest.get("events") or {}).keys()):
      props_schema[ename] = {"$ref": "#/$defs/Action"}
    comp_entry: dict[str, Any] = {
        "type": "object",
        "properties": props_schema,
        "required": required,
        "additionalProperties": pkg.implicit,
    }
    if pkg.manifest.get("description"):
      comp_entry["description"] = pkg.manifest["description"]
    if bool(pkg.manifest.get("children")):
      comp_entry["children"] = True
    components[pkg.component] = comp_entry

  return {
      "$schema": "https://json-schema.org/draft/2020-12/schema",
      "x-aether-generator": A2UI_CATALOG_GENERATOR,
      "catalogId": A2UI_CATALOG_ID,
      "title": "Aether Native Views A2UI v1.0 Component Catalog",
      "extends": A2UI_BASIC_CATALOG_ID,
      "$defs": {
          "DataBinding": {
              "type": "object",
              "properties": {
                  "@path": {"type": "string"},
                  "path": {"type": "string"},
              },
          },
          "Action": {
              "type": "object",
              "properties": {
                  "event": {
                      "type": "object",
                      "properties": {
                          "name": {"type": "string"},
                          "context": {"type": "object"},
                      },
                      "required": ["name"],
                  },
                  "functionCall": {"type": "object"},
              },
          },
      },
      "components": components,
  }


def write_a2ui_catalog(dist_dir: str, packages: list[Package]) -> str:
  """Writes `dist/a2ui/catalog.json` for `packages` and returns its path."""
  out_path = os.path.join(dist_dir, A2UI_CATALOG_REL_PATH)
  os.makedirs(os.path.dirname(out_path), exist_ok=True)
  if os.path.exists(out_path):
    os.chmod(out_path, 0o644)
  with open(out_path, "w", encoding="utf-8") as f:
    json.dump(a2ui_catalog_data(packages), f, indent=2, sort_keys=True)
    f.write("\n")
  os.chmod(out_path, 0o644)
  return out_path


def remove_stale_a2ui_catalog(dist_dir: str) -> bool:
  """Deletes a `dist/a2ui/catalog.json` this module wrote, if any.

  Called when the app no longer has packages, so a previous build's catalog
  doesn't keep advertising removed views (the compiler then regenerates its
  own fallback).

  Args:
    dist_dir: The app's distribution directory (holding `a2ui/catalog.json`).

  Returns:
    Whether a file was removed.
  """
  out_path = os.path.join(dist_dir, A2UI_CATALOG_REL_PATH)
  try:
    with open(out_path, "r", encoding="utf-8") as f:
      existing = json.load(f)
  except (OSError, ValueError):
    return False
  if (
      not isinstance(existing, dict)
      or existing.get("x-aether-generator") != A2UI_CATALOG_GENERATOR
  ):
    return False
  os.chmod(out_path, 0o644)
  os.remove(out_path)
  return True


# ---------------------------------------------------------------------------
# Web staging
# ---------------------------------------------------------------------------


def _build_allowed(pkg: Package, config: dict[str, Any]) -> bool:
  """First-party and path packages build; git and npm ones need the app to opt

  in with `"allow_build": true` on their `native_views` entry, since the command
  comes from someone else's repository.
  """
  if "git" not in pkg.source and "npm" not in pkg.source:
    return True
  entry = (config.get("native_views") or {}).get(pkg.name)
  return isinstance(entry, dict) and entry.get("allow_build") is True


def _build_stale(pkg: Package, build: dict[str, Any]) -> bool:
  outputs = [os.path.join(pkg.root, o) for o in build["outputs"]]
  if not all(os.path.isfile(o) for o in outputs):
    return True
  inputs = _expand_globs(pkg.root, build.get("inputs") or [])
  if not inputs:
    return False
  newest_input = max(os.path.getmtime(i) for i in inputs)
  return any(os.path.getmtime(o) < newest_input for o in outputs)


def run_package_builds(
    packages: list[Package],
    config: dict[str, Any],
    run: Any = subprocess.run,
    log: Any = print,
) -> list[str]:
  """Runs each package's `build` command whose outputs are missing or older

  than its `inputs`. The command runs in the package root without a shell.
  Returns the names of the packages built; raises PackageError when a build
  isn't allowed, fails, or doesn't produce its outputs.
  """
  built = []
  for pkg in packages:
    build = pkg.manifest.get("build")
    if not build or not _build_stale(pkg, build):
      continue
    if not _build_allowed(pkg, config):
      raise PackageError(
          f"{pkg.name} needs a build step ({' '.join(build['command'])}) to"
          " produce its outputs. Third-party builds run only when the app opts"
          f' in: set "allow_build": true on native_views["{pkg.name}"].'
      )
    log(f"  🔨 Building {pkg.name}: {' '.join(build['command'])}")
    try:
      result = run(build["command"], cwd=pkg.root, check=False)
    except OSError as e:
      raise PackageError(f"{pkg.name}: build failed to start: {e}") from e
    if getattr(result, "returncode", 1) != 0:
      raise PackageError(
          f"{pkg.name}: build exited with {getattr(result, 'returncode', '?')}"
      )
    missing = [
        o
        for o in build["outputs"]
        if not os.path.isfile(os.path.join(pkg.root, o))
    ]
    if missing:
      raise PackageError(f"{pkg.name}: build did not produce {missing}")
    built.append(pkg.name)
  return built


def find_compiler_cli(app_dir: str) -> str | None:
  """The JSX compiler binary, looked up as `bin/aether compile` does.

  `$AETHER_COMPILER`, the standalone distribution's `bin/` (`$AETHER_HOME`, or
  beside the `tools/` this file is in), `$AETHER_TOOLS_DIR`, then the build
  output tree (`$AETHER_OUT_ROOT`, or `bazel-bin` of the checkout).
  """
  name = "aether_compiler_cli"
  tools_dir = os.path.dirname(os.path.abspath(__file__))
  checkout = os.path.dirname(tools_dir)
  env = os.environ
  out_root = env.get("AETHER_OUT_ROOT") or os.path.join(checkout, "bazel-bin")
  candidates = [env.get("AETHER_COMPILER", "")]
  if sys.platform == "darwin":
    candidates.append(
        os.path.join(out_root, "compilers", "jsx", f"{name}.darwin_arm64")
    )
  if env.get("AETHER_HOME"):
    candidates.append(os.path.join(env["AETHER_HOME"], "bin", name))
  candidates += [
      os.path.join(checkout, "bin", name),
      os.path.join(os.path.dirname(checkout), "bin", name),
      os.path.join(env.get("AETHER_TOOLS_DIR") or tools_dir, name),
      os.path.join(out_root, "compilers", "jsx", name),
      os.path.join(app_dir, "bin", name),
  ]
  for path in candidates:
    if path and os.path.isfile(path) and os.access(path, os.X_OK):
      return os.path.abspath(path)
  return shutil.which(name)


def _walk_files(root: str) -> list[str]:
  out = []
  for dirpath, dirnames, filenames in os.walk(root):
    dirnames.sort()
    out += [os.path.join(dirpath, name) for name in sorted(filenames)]
  return out


def _matched_app_files(
    pkg: Package, app_dir: str, patterns: list[str]
) -> list[str]:
  """The app's files an asset compiler's `match` names."""
  real_app = os.path.realpath(app_dir)
  out = []
  for path in _expand_globs(app_dir, patterns):
    rel = os.path.relpath(path, app_dir).replace(os.sep, "/")
    if any(part in _IGNORED_DIRS for part in rel.split("/")[:-1]):
      continue
    real = os.path.realpath(path)
    if os.path.commonpath([real_app, real]) != real_app:
      raise PackageError(
          f"{pkg.name}: asset compiler input {rel} links outside the app"
      )
    out.append(path)
  return out


def asset_compiler_sources(packages: list[Package], app_dir: str) -> set[str]:
  """Every app file some package's `asset_compilers` compiles.

  A file linked from outside the app is left to `run_asset_compilers`, which
  refuses it.
  """
  app_dir = os.path.abspath(app_dir)
  out: set[str] = set()
  for pkg in packages:
    for compiler in pkg.manifest.get("asset_compilers") or []:
      try:
        out.update(_matched_app_files(pkg, app_dir, compiler["match"]))
      except PackageError:
        continue
  return out


def _asset_inputs_hash(
    pkg: Package,
    compiler: dict[str, Any],
    app_dir: str,
    matched: list[str],
    compiler_cli: str | None,
) -> str:
  """A hash of everything that decides what the command writes.

  The Aether compiler is part of it: a command that uses `$AETHER_COMPILER`
  writes what that version emits.
  """
  h = hashlib.sha256()

  def add(*parts: str) -> None:
    for part in parts:
      h.update(part.encode("utf-8") + b"\0")
    h.update(b"\n")

  add("asset-compiler-1", pkg.name, pkg.version, *compiler["command"])
  add("aether", _sha256_file(compiler_cli) if compiler_cli else "")
  for path in matched:
    add("app", os.path.relpath(path, app_dir), _sha256_file(path))
  inputs = _expand_globs(pkg.root, compiler.get("inputs") or [])
  for path in inputs:
    add("package", os.path.relpath(path, pkg.root), _sha256_file(path))
  return h.hexdigest()[:32]


def _run_asset_command(
    pkg: Package,
    command: list[str],
    app_dir: str,
    dest: str,
    compiler_cli: str | None,
    lock_dir: str | None,
    run: Any,
) -> None:
  """Runs `command` into a new folder and moves that to `dest`.

  Whatever fails, `dest` is either complete or absent.
  """
  parent = os.path.dirname(dest)
  os.makedirs(parent, exist_ok=True)
  tmp = tempfile.mkdtemp(prefix=".tmp-", dir=parent)
  env = dict(os.environ, AETHER_PROJECT_ROOT=app_dir)
  if compiler_cli:
    env["AETHER_COMPILER"] = compiler_cli
  if lock_dir:
    # Where the compiler finds aether.lock.json when it isn't in the app.
    env["AETHER_DIST_DIR"] = os.path.abspath(lock_dir)
  try:
    # The command writes to this process's stdout and stderr itself, so its
    # diagnostics arrive as it wrote them. What was printed before it must not
    # come after.
    sys.stdout.flush()
    try:
      result = run(
          [*command, "--app", app_dir, "--out", tmp],
          cwd=pkg.root,
          env=env,
          check=False,
      )
    except OSError as e:
      raise PackageError(
          f"{pkg.name}: asset compiler failed to start: {e}"
      ) from e
    code = getattr(result, "returncode", 1)
    if code != 0:
      raise PackageError(f"{pkg.name}: asset compiler exited with {code}")
    for dirpath, dirnames, filenames in os.walk(tmp):
      for name in dirnames + filenames:
        path = os.path.join(dirpath, name)
        is_dir = os.path.isdir(path)
        if os.path.islink(path) or not (is_dir or os.path.isfile(path)):
          raise PackageError(
              f"{pkg.name}: asset compiler wrote"
              f" {os.path.relpath(path, tmp)}, which is not a regular file"
          )
        os.chmod(path, 0o755 if is_dir else 0o644)
    os.chmod(tmp, 0o755)
    try:
      os.rename(tmp, dest)
    except OSError:
      # Another build finished the same work first.
      if not os.path.isdir(dest):
        raise
  finally:
    shutil.rmtree(tmp, ignore_errors=True)


def run_asset_compilers(
    packages: list[Package],
    config: dict[str, Any],
    app_dir: str,
    lock_dir: str | None = None,
    run: Any = subprocess.run,
    log: Any = print,
) -> list[Package]:
  """Runs each package's `asset_compilers` over the app's files (README §8.6).

  A compiler whose `match` names no file does nothing. Output is cached by
  content in `<app>/.aether/assets/<package>/<hash>/`, and the two newest are
  kept for each compiler. Returns the packages with `app_assets` set, for the
  staging functions; raises PackageError when a compiler isn't allowed or
  fails.
  """
  app_dir = os.path.abspath(app_dir)
  compiler_cli: str | None = None
  looked_up = False
  out = []
  for pkg in packages:
    compilers = pkg.manifest.get("asset_compilers") or []
    cache = os.path.join(app_dir, ASSET_CACHE_DIR, _safe_dir_name(pkg.name))
    assets: list[AppAssets] = []
    for compiler in compilers:
      matched = _matched_app_files(pkg, app_dir, compiler["match"])
      if not matched:
        continue
      if not _build_allowed(pkg, config):
        raise PackageError(
            f"{pkg.name} compiles the app's files"
            f" ({' '.join(compiler['command'])}). Third-party commands run only"
            ' when the app opts in: set "allow_build": true on'
            f' native_views["{pkg.name}"].'
        )
      if not looked_up:
        compiler_cli, looked_up = find_compiler_cli(app_dir), True
      digest = _asset_inputs_hash(pkg, compiler, app_dir, matched, compiler_cli)
      dest = os.path.join(cache, digest)
      count = f"{len(matched)} file{'' if len(matched) == 1 else 's'}"
      if os.path.isdir(dest):
        log(f"  ♻️  {pkg.name}: app assets are up to date ({count})")
        os.utime(dest)
      else:
        log(f"  🔨 {pkg.name}: compiling app assets ({count})")
        _run_asset_command(
            pkg,
            compiler["command"],
            app_dir,
            dest,
            compiler_cli,
            lock_dir,
            run,
        )
      assets.append(AppAssets(dest, compiler.get("exclude") or {}))
    if assets:
      _prune_asset_cache(cache, {a.root for a in assets}, 2 * len(compilers))
    out.append(dataclasses.replace(pkg, app_assets=tuple(assets)))
  return out


def _prune_asset_cache(cache: str, in_use: set[str], keep: int) -> None:
  entries = [
      os.path.join(cache, name)
      for name in os.listdir(cache)
      if not name.startswith(".")
  ]
  entries.sort(key=lambda p: (p in in_use, os.path.getmtime(p)), reverse=True)
  for path in entries[keep:]:
    shutil.rmtree(path, ignore_errors=True)


def _stage_app_assets(pkg: Package, platform: str, dest: str) -> int:
  """Replaces `dest` with the package's app assets for `platform`."""
  if os.path.isdir(dest):
    shutil.rmtree(dest)
  seen: set[str] = set()
  for assets in pkg.app_assets:
    for path, rel in assets.files(platform):
      if rel in seen:
        raise PackageError(f"{pkg.name}: two asset compilers wrote {rel}")
      seen.add(rel)
      target = os.path.join(dest, rel)
      os.makedirs(os.path.dirname(target), exist_ok=True)
      shutil.copyfile(path, target)
      os.chmod(target, 0o644)
  return len(seen)


def stage_app_assets(
    packages: list[Package], platform: str, dest_dir: str
) -> int:
  """Stages what the packages' asset compilers wrote for `platform`.

  Each package's files go under `<dest_dir>/aether_native_views/<Component>/`
  with their folders; what an earlier build left there is removed. `dest_dir` is
  the app's Android assets or Apple resources. Returns the number of files.
  """
  root = os.path.join(dest_dir, APP_ASSETS_DIR)
  if os.path.isdir(root):
    shutil.rmtree(root)
  return sum(
      _stage_app_assets(pkg, platform, os.path.join(root, pkg.component))
      for pkg in packages
      if pkg.implements(platform)
  )


def stage_script_modules(
    packages: list[Package],
    platform: str,
    dest_dir: str,
    search_roots: list[str] | None = None,
) -> str | None:
  """Stages the packages' script modules for `platform` under

  `<dest_dir>/aether_script_modules/` and writes the index the client SDKs
  register them from (`<dest_dir>/aether_script_modules.json`).

  Returns the index path, or None (after removing stale output) when no package
  has a module for `platform`.
  """
  root = os.path.join(dest_dir, SCRIPT_MODULES_DIR)
  index_path = os.path.join(dest_dir, SCRIPT_MODULES_INDEX)
  if os.path.isdir(root):
    shutil.rmtree(root)
  modules = []
  for pkg in packages:
    for i, m in enumerate(pkg.script_modules(platform, search_roots)):
      owner = next(
          (x["package"] for x in modules if x["name"] == m["name"]), None
      )
      if owner is not None:
        raise PackageError(
            f"script module '{m['name']}' is declared by both {owner} and"
            f" {pkg.name}"
        )
      rel_dir = (
          f"{re.sub(r'[^A-Za-z0-9_]+', '_', m['name'].lstrip('@')).strip('_')}_{i}"
      )
      staged = []
      for j, src in enumerate(m["sources"]):
        rel = f"{SCRIPT_MODULES_DIR}/{rel_dir}/{j}_{os.path.basename(src)}"
        dest = os.path.join(dest_dir, rel)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        shutil.copyfile(src, dest)
        os.chmod(dest, 0o644)
        staged.append(rel)
      staged_chunks: dict[str, list[str]] = {}
      for chunk_id, chunk_srcs in sorted((m.get("chunks") or {}).items()):
        chunk_rels = []
        for j, src in enumerate(chunk_srcs):
          rel = (
              f"{SCRIPT_MODULES_DIR}/{rel_dir}/chunks/{chunk_id}/"
              f"{j}_{os.path.basename(src)}"
          )
          dest = os.path.join(dest_dir, rel)
          os.makedirs(os.path.dirname(dest), exist_ok=True)
          shutil.copyfile(src, dest)
          os.chmod(dest, 0o644)
          chunk_rels.append(rel)
        staged_chunks[chunk_id] = chunk_rels
      entry: dict[str, Any] = {
          "package": pkg.name,
          "name": m["name"],
          "sources": staged,
          "limits": m["limits"],
          "kernel_extensions": m["kernel_extensions"],
      }
      if staged_chunks:
        entry["chunks"] = staged_chunks
      modules.append(entry)
  if not modules:
    if os.path.exists(index_path):
      os.remove(index_path)
    return None
  os.makedirs(dest_dir, exist_ok=True)
  with open(index_path, "w", encoding="utf-8") as f:
    json.dump({"version": 1, "modules": modules}, f, indent=2, sort_keys=True)
    f.write("\n")
  return index_path


def stage_web(
    packages: list[Package],
    dist_native_views: str,
    search_roots: list[str],
    client_version: str,
    warn: Any = print,
) -> None:
  """Stages each package's web files into `<dist_native_views>/<Component>/`.

  The entry is staged as `web.html` (a template) or `web.js` (a module), with
  its `assets` and resolved `vendor` files, plus the `native_views.json`
  stamp and `dist/a2ui/catalog.json`. Shared by `bin/aether build`
  (build_app.py) and the hermetic Bazel bundle (`aether_app_dist`). What the
  package's asset compilers wrote goes in `app/`.
  """
  dist_dir = os.path.dirname(os.path.abspath(dist_native_views))
  staged_packages = filter_client_runtime_packages(packages, [dist_dir])
  staged_components = {pkg.component for pkg in staged_packages}
  for pkg in packages:
    if pkg.component not in staged_components:
      stale_dir = os.path.join(dist_native_views, pkg.component)
      if os.path.isdir(stale_dir):
        shutil.rmtree(stale_dir, ignore_errors=True)
  for pkg in staged_packages:
    entry = pkg.web_entry()
    if not entry:
      continue
    view_dist_dir = os.path.join(dist_native_views, pkg.component)
    os.makedirs(view_dist_dir, exist_ok=True)
    staged = [
        (entry, "web.html" if entry.endswith((".html", ".htm")) else "web.js")
    ]
    web_hf = pkg.web_host_functions()
    assets = pkg.web_assets()
    staged += [(a, os.path.relpath(a, pkg.root)) for a in assets]
    if web_hf and os.path.abspath(web_hf) not in {os.path.abspath(a) for a in assets}:
      staged.append((web_hf, os.path.relpath(web_hf, pkg.root)))
    vendor, missing = pkg.web_vendor(search_roots)
    staged += vendor
    for rel in missing:
      warn(
          f"⚠️  [Native Views] {pkg.name}: no source found for vendored"
          f" '{rel}'; the web view will render its fallback"
      )
    real_view_dist = os.path.abspath(view_dist_dir)
    _stage_app_assets(
        pkg, "web", os.path.join(view_dist_dir, WEB_APP_ASSETS_DIR)
    )
    for fsrc, rel in staged:
      norm_rel = rel.replace(os.sep, "/")
      if not _is_valid_relative_subpath(norm_rel):
        raise PackageError(
            f"{pkg.name}: staged web path escapes dist directory: {rel}"
        )
      fdest = os.path.abspath(os.path.join(real_view_dist, rel))
      if (
          os.path.commonpath([real_view_dist, fdest]) != real_view_dist
          or fdest == real_view_dist
      ):
        raise PackageError(
            f"{pkg.name}: staged web path escapes dist directory: {rel}"
        )
      os.makedirs(os.path.dirname(fdest), exist_ok=True)
      if os.path.exists(fdest):
        os.chmod(fdest, 0o644)
      shutil.copyfile(fsrc, fdest)
      os.chmod(fdest, 0o644)
  write_app_declarations(dist_dir, packages)
  if staged_packages:
    os.makedirs(dist_native_views, exist_ok=True)
    with open(
        os.path.join(dist_native_views, "native_views.json"),
        "w",
        encoding="utf-8",
    ) as f:
      json.dump(
          stamp_data(staged_packages, "web", client_version),
          f,
          indent=2,
          sort_keys=True,
      )
      f.write("\n")
  else:
    stamp_path = os.path.join(dist_native_views, "native_views.json")
    if os.path.isfile(stamp_path):
      os.remove(stamp_path)
    if os.path.isdir(dist_native_views) and not os.listdir(dist_native_views):
      os.rmdir(dist_native_views)
  if packages:
    write_a2ui_catalog(dist_dir, packages)
  else:
    remove_stale_a2ui_catalog(dist_dir)


def run_gym(argv: list[str], run: Any = subprocess.run) -> int:
  """`gym [--app APP] ARGS...`: a package's tool for testing what an app wrote.

  Runs the `gym` command of the app's package that has one, in the current
  directory, with ARGS and `--app APP` (README.md §8.7). Returns its exit code.
  """
  args = list(argv)
  app = os.getcwd()
  if "--app" in args[:-1]:
    at = args.index("--app")
    app = args[at + 1]
    del args[at : at + 2]
  app = os.path.abspath(app)
  try:
    config_path = os.path.join(app, "aether_app_config.json")
    if not os.path.exists(config_path):
      raise PackageError(
          f"{app} has no aether_app_config.json; run this in an app or pass"
          " --app <dir>"
      )
    with open(config_path, "r", encoding="utf-8") as f:
      config = json.load(f)
    found = [
        p for p in resolve_app_packages(app, config) if "gym" in p.manifest
    ]
    if not found:
      raise PackageError(
          "none of this app's native_views has a gym (the 'gym' field of a"
          " package's aether_native_view.json)"
      )
    pkg = found[0]
    command = list(pkg.manifest["gym"]["command"])
    if not _build_allowed(pkg, config):
      raise PackageError(
          f"{pkg.name} runs its own program ({' '.join(command)}). Third-party"
          ' programs run only when the app opts in: set "allow_build": true on'
          f' native_views["{pkg.name}"].'
      )
    # The user's own paths are relative to where they are, not to the package.
    for i, part in enumerate(command):
      path = os.path.join(pkg.root, part)
      if os.path.isfile(path):
        command[i] = path
    env = dict(os.environ)
    compiler = find_compiler_cli(app)
    if compiler:
      env["AETHER_COMPILER"] = compiler
    return run(command + args + ["--app", app], env=env, check=False).returncode
  except (PackageError, OSError, ValueError) as e:
    print(f"❌ [Native Views] {e}", file=sys.stderr)
    return 1


def main(argv: list[str] | None = None) -> int:
  """`stage-web --app APP --dist DIST`: the hermetic web staging step.

  `empty-registry --platform PLATFORM --out FILE` writes the registry
  `scaffolder.py` stages for an app with no native view packages; the harness
  compile checks build against it. `empty-host-functions --platform PLATFORM
  --out FILE` does the same for the `AppHostFunctions` of an app with no
  `src/host_functions/` file.

  `web-plugins --app APP --out FILE` writes only the stamp's `web_plugins`, for
  the Bazel action that builds the web runtime before the packages are staged.

  `gym [--app APP] ARGS...` runs a package's own test tool (`run_gym`).

  Resolves the app's packages, checks `client_versions.json` without writing
  it (and without writing `aether.lock.json`: the app is read-only here), and
  stages their web files into `DIST/native_views/`.
  """
  given = sys.argv[1:] if argv is None else argv
  if given[:1] == ["gym"]:
    return run_gym(given[1:])

  import argparse  # pylint: disable=g-import-not-at-top

  parser = argparse.ArgumentParser(description=main.__doc__)
  sub = parser.add_subparsers(dest="cmd", required=True)
  stage = sub.add_parser("stage-web")
  stage.add_argument(
      "--app", required=True, help="App directory (aether_app_config.json)"
  )
  stage.add_argument("--dist", required=True, help="Distribution directory")
  stage.add_argument(
      "--first-party", default=None, help="First-party packages directory"
  )
  stage.add_argument(
      "--search-root",
      action="append",
      default=[],
      help=(
          "Where `web.vendor` paths are looked up (repeatable; default: cwd and"
          " the app)"
      ),
  )
  plugins = sub.add_parser("web-plugins")
  plugins.add_argument("--app", required=True, help="App directory")
  plugins.add_argument("--out", required=True, help="File to write")
  plugins.add_argument(
      "--first-party", default=None, help="First-party packages directory"
  )
  registry = sub.add_parser(
      "empty-registry",
      help=(
          "Write the native views registry of an app with no packages, which"
          " the harness compile checks build against"
      ),
  )
  registry.add_argument(
      "--platform", required=True, choices=["android", "ios", "macos"]
  )
  registry.add_argument("--out", required=True, help="File to write")
  host_functions = sub.add_parser(
      "empty-host-functions",
      help=(
          "Write the AppHostFunctions of an app with no src/host_functions/"
          " file, which the harness compile checks build against"
      ),
  )
  host_functions.add_argument(
      "--platform", required=True, choices=["android", "ios", "macos"]
  )
  host_functions.add_argument("--out", required=True, help="File to write")
  decls = sub.add_parser(
      "declarations",
      help=(
          "Write aether_native_views.d.ts for an app and/or all first-party"
          " packages"
      ),
  )
  decls.add_argument("--out", required=True, help="File to write")
  decls.add_argument("--app", default=None, help="Optional app directory")
  decls.add_argument(
      "--first-party", default=None, help="First-party packages directory"
  )
  decls.add_argument(
      "--all-first-party",
      action="store_true",
      help="Include every first-party @aether/* package",
  )
  args = parser.parse_args(argv)
  if args.cmd == "declarations":
    fp_root = args.first_party or default_first_party_root()
    by_name: dict[str, Package] = {}
    if args.app:
      app_dir = os.path.abspath(args.app)
      cfg_path = os.path.join(app_dir, "aether_app_config.json")
      cfg: dict[str, Any] = {}
      if os.path.exists(cfg_path):
        with open(cfg_path, "r", encoding="utf-8") as f:
          cfg = json.load(f)
      for pkg in resolve_app_packages(app_dir, cfg, fp_root, hermetic=True):
        by_name[pkg.name] = pkg
    if args.all_first_party and os.path.isdir(fp_root):
      for entry in sorted(os.listdir(fp_root)):
        cand = os.path.join(fp_root, entry)
        if os.path.isfile(os.path.join(cand, MANIFEST_NAME)):
          pkg = load_package(cand, {"first_party": "*"})
          by_name.setdefault(pkg.name, pkg)
    pkgs = sorted(by_name.values(), key=lambda p: p.name)
    with open(args.out, "w", encoding="utf-8") as f:
      f.write(typescript_declarations(pkgs))
    return 0
  if args.cmd in ("empty-registry", "empty-host-functions"):
    if args.cmd == "empty-registry":
      source = (
          kotlin_registry([])
          if args.platform == "android"
          else swift_registry([], platform=args.platform)
      )
    else:
      source = (
          kotlin_default_host_functions()
          if args.platform == "android"
          else swift_default_host_functions()
      )
    with open(args.out, "w", encoding="utf-8") as f:
      f.write(source)
    return 0
  app = os.path.abspath(args.app)
  try:
    config_path = os.path.join(app, "aether_app_config.json")
    config: dict[str, Any] = {}
    if os.path.exists(config_path):
      with open(config_path, "r", encoding="utf-8") as f:
        config = json.load(f)
    packages = resolve_app_packages(
        app, config, args.first_party, hermetic=True
    )
    if args.cmd == "web-plugins":
      with open(args.out, "w", encoding="utf-8") as f:
        json.dump({"web_plugins": web_plugin_needs(packages)}, f)
      return 0
    reconcile_client_versions(app, config, packages, write=False)
    stage_web(
        packages,
        os.path.join(os.path.abspath(args.dist), "native_views"),
        [os.path.abspath(r) for r in args.search_root] or [os.getcwd(), app],
        client_version_for(config, "web"),
    )
  except (PackageError, OSError, ValueError) as e:
    print(f"❌ [Native Views] {e}")
    return 1
  return 0


if __name__ == "__main__":
  raise SystemExit(main())
