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

"""Runtime binary size ratchet and localized benchmark documentation verifier.

Enforces two invariants across Aether builds and localized documentation:

1. Build size ratchets (`tools/testdata/runtime_size_ledger.json`):
   - Two-way gzipped size ratchets over the shared Rust core sources (including
     generated UPB/JNI/C-ABI accessors) and the Android, iOS, and Flutter SDK
     sources (including generated `UpbNode*` bridges).
   - Dependency allowlist ratchets on `client/core/{android,flutter,ios}/BUILD`
     so new crates cannot be linked into mobile runtimes without updating the
     size ledger.
   - Linker, strip, `-Osize`, UniFFI archive-pruning, and conditional ProGuard
     flag guards across mobile build configurations.
   - Shared-library checks: on host (`x86_64`) test runs, verifies the lean
     libraries stay below their size ceilings and save at least 3 MB compressed
     over the Boa-enabled libraries; on `arm64` release builds (or when invoked
     with `--measure-release`), enforces exact two-way byte ratchets, absence of
     `.eh_frame_hdr`, and strict `.dynsym` export allowlists (`JNI_OnLoad` on
     Android JNI, `c_*` on Flutter FFI).

2. Localized documentation sync (`apps/aetherux/src/docs/{,<locale>/}why.md` and
   `react_native.md`):
   - Cross-checks the summary numbers in `runtime_size_ledger.json` against the
     underlying `arm64` byte counts, and verifies that the web runtime sizes in
     `client/web/runtime/plan/testdata/size_ledger.json` stay under the rounded
     upper bounds the docs publish ("under 40 kB"). The exact web byte ratchet
     is `//client/web/runtime/plan:aether_runtime_build_test`'s job, so routine
     web runtime changes don't churn translated docs.
   - Parses the code-generation, agent-loop, and runtime-cost tables and their
     prose breakdowns across English and every translated locale (`es`, `ja`,
     `ar`, and any future locale directory) so build size changes and locale
     translations cannot drift out of sync.
   - Checks that `index.md`, `web.md`, and `release_packages.md` in every
     locale state the web size bounds.
"""

import argparse
import gzip
import json
import os
import re
import shutil
import struct
import subprocess
import sys
from typing import Any

_SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
DEFAULT_PROJECT_ROOT = os.path.dirname(_SCRIPT_DIR)
LEDGER_REL_PATH = "tools/testdata/runtime_size_ledger.json"
WEB_LEDGER_REL_PATH = "client/web/runtime/plan/testdata/size_ledger.json"

EM_X86_64 = 62
EM_AARCH64 = 183

_LINKER_STD_SYMBOLS = frozenset({
    "__bss_end__",
    "__bss_start",
    "__bss_start__",
    "__end__",
    "_bss_end__",
    "_edata",
    "_end",
    "_fini",
    "_init",
})

_FORBIDDEN_IOS_ARCHIVE_PREFIXES = (
    "libuniffi_bindgen-",
    "libuniffi_pipeline-",
    "libuniffi_meta-",
    "libuniffi_testing-",
    "libuniffi_udl-",
    "libweedle-",
    "libgoblin-",
    "libclap-",
    "libclap_builder-",
    "libclap_lex-",
    "libanstyle-",
    "libcamino-",
    "libfs_err-",
    "libaskama",
    "libtoml-",
    "libtoml_",
    "libcargo_metadata-",
    "libtokio-",
    "libmio-",
    "libtest-",
)

_REQUIRED_DOC_LOCALES = ("en", "es", "ja", "ar")

# Published web runtime size bounds (`published_metrics.runtime_cost.web`) and
# the `size_ledger.json` config each one bounds. Docs say "under N kB"; the
# measured `min_gz_bytes` must stay strictly below N * 1000.
WEB_SIZE_BOUNDS = {
    "core_only_max_kb": "core_only",
    "range_patching_max_kb": "tablebench",
    "standard_spa_max_kb": "standard_spa",
    "all_plugins_max_kb": "blank_template",
}

# Docs (in English and every locale directory) that publish web size bounds,
# and which bounds each must state as `N kB`.
_WEB_BOUND_DOCS = (
    ("index.md", ("core_only_max_kb",)),
    ("why.md", tuple(WEB_SIZE_BOUNDS)),
    ("web.md", tuple(WEB_SIZE_BOUNDS)),
    ("release_packages.md", ("core_only_max_kb", "standard_spa_max_kb")),
)


def gz9_size(data: bytes) -> int:
  """Returns the deterministic `gzip -9` byte length of `data`."""
  return len(gzip.compress(data, compresslevel=9, mtime=0))


def load_json(path: str) -> dict[str, Any]:
  """Reads and parses a UTF-8 JSON file."""
  with open(path, "r", encoding="utf-8") as f:
    return json.load(f)


def _candidate_out_roots(project_root: str) -> list[str]:
  """Returns candidate build and genfiles roots for `project_root`."""
  roots: list[str] = []
  env_out = os.environ.get("AETHER_OUT_ROOT")
  if env_out:
    roots.append(env_out)
    for src_tok, dst_tok in (("/bin/", "/genfiles/"), ("-bin/", "-genfiles/")):
      gen_sibling = env_out.replace(src_tok, dst_tok)
      if gen_sibling != env_out:
        roots.append(gen_sibling)
  roots.append(os.path.join(project_root, "bazel-bin"))
  roots.append(os.path.join(project_root, "bazel-genfiles"))
  curr = os.path.dirname(project_root)
  while curr and curr != os.path.dirname(curr):
    if os.path.isfile(os.path.join(curr, "WORKSPACE")):
      rel_pkg = os.path.relpath(project_root, curr)
      for entry in sorted(os.listdir(curr)):
        if entry.endswith(("-bin", "-genfiles")):
          roots.append(os.path.join(curr, entry, rel_pkg))
        elif entry.endswith("-out"):
          out_base = os.path.join(curr, entry)
          if os.path.isdir(out_base):
            for cfg in sorted(os.listdir(out_base)):
              for tree in ("genfiles", "bin"):
                cand = os.path.join(out_base, cfg, tree, rel_pkg)
                if os.path.isdir(cand):
                  roots.append(cand)
      break
    curr = os.path.dirname(curr)
  return roots


def resolve_project_file(project_root: str, rel_path: str) -> str | None:
  """Resolves `rel_path` in `project_root` or configured build output roots."""
  direct = os.path.join(project_root, rel_path)
  if os.path.isfile(direct):
    return direct
  for out_root in _candidate_out_roots(project_root):
    cand = os.path.join(out_root, rel_path)
    if os.path.isfile(cand):
      return cand
  return None


def _require_text(project_root: str, rel_path: str) -> str:
  resolved = resolve_project_file(project_root, rel_path)
  if not resolved:
    raise AssertionError(
        f"Missing required input file: {rel_path} (under {project_root})"
    )
  with open(resolved, "r", encoding="utf-8") as f:
    return f.read()


def extract_starlark_string_list(build_text: str, name: str) -> list[str]:
  """Extracts string literals from a named list assignment or filegroup."""
  # Match either `NAME = [ ... ]` (optionally followed by `+ select(...)`)
  # or `filegroup(name = "NAME", srcs = [ ... ])`.
  assign_pat = re.compile(
      r"^" + re.escape(name) + r"\s*=\s*\[(.*?)\]",
      re.MULTILINE | re.DOTALL,
  )
  m = assign_pat.search(build_text)
  if not m:
    fg_pat = re.compile(
        r'filegroup\(\s*name\s*=\s*"'
        + re.escape(name)
        + r'".*?srcs\s*=\s*\[(.*?)\]',
        re.DOTALL,
    )
    m = fg_pat.search(build_text)
  if not m:
    raise AssertionError(f"Could not find list `{name}` in BUILD file")
  return re.findall(r'"([^"]+)"', m.group(1))


def normalize_dep_label(label: str) -> str:
  """Normalizes a Bazel label to its target name across monorepo and OSS.

  Crate labels (`//deps/rust:regex-lite`, `//deps/rust:jni_v0_21`, and the
  open-source hubs' `@crate_index//:regex-lite`) use the crates.io package
  name, sometimes with a version suffix; they normalize to the Rust crate name
  (`regex_lite`, `jni`).
  """
  if ":" in label:
    name = label.rsplit(":", 1)[1]
  else:
    name = label.rstrip("/").rsplit("/", 1)[-1]
  if label.startswith("@crate_index") or "/deps/rust:" in label:
    name = re.sub(r"_v\d+(?:_\d+)*$", "", name.replace("-", "_"))
  return name


def collect_core_dependency_lists(project_root: str) -> dict[str, list[str]]:
  """Extracts normalized dependency lists for Android, Flutter, and iOS cores."""
  android_build = _require_text(project_root, "client/core/android/BUILD")
  flutter_build = _require_text(project_root, "client/core/flutter/BUILD")
  ios_build = _require_text(project_root, "client/core/ios/BUILD")
  return {
      "android_core_deps": sorted(
          normalize_dep_label(d)
          for d in extract_starlark_string_list(
              android_build, "_ANDROID_CORE_DEPS"
          )
      ),
      "flutter_core_deps": sorted(
          normalize_dep_label(d)
          for d in extract_starlark_string_list(
              flutter_build, "_FLUTTER_CORE_DEPS"
          )
      ),
      "ios_core_deps": sorted(
          normalize_dep_label(d)
          for d in extract_starlark_string_list(ios_build, "_IOS_CORE_DEPS")
      ),
  }


def _bundle_gz_stats(files_by_rel: dict[str, str]) -> dict[str, int]:
  chunks: list[bytes] = []
  for rel in sorted(files_by_rel):
    with open(files_by_rel[rel], "rb") as f:
      data = f.read()
    chunks.append(f"// --- {rel} ---\n".encode("utf-8") + data + b"\n")
  joined = b"".join(chunks)
  return {
      "file_count": len(files_by_rel),
      "raw_bytes": len(joined),
      "gz9_bytes": gz9_size(joined),
  }


def measure_source_bundles(
    project_root: str, require_generated: bool = True
) -> dict[str, dict[str, int]]:
  """Measures deterministic `gzip -9` sizes of core and platform SDK sources."""
  # 1. Shared Rust core production sources + generated UPB/JNI/C-ABI accessors.
  core_build = _require_text(project_root, "core/BUILD")
  core_rels: set[str] = set()
  for group in ("core_common_srcs", "core_jni_srcs", "core_c_abi_srcs"):
    for item in extract_starlark_string_list(core_build, group):
      core_rels.add(f"core/{item}")
  generated_core_rels = (
      "core/src/jni_node_accessors.rs",
      "core/src/c_node_accessors.rs",
      "core/src/node_shallow_copy.rs",
  )
  core_files: dict[str, str] = {}
  for rel in sorted(core_rels):
    resolved = resolve_project_file(project_root, rel)
    if not resolved:
      raise AssertionError(f"Missing core source file: {rel}")
    core_files[rel] = resolved
  for rel in generated_core_rels:
    resolved = resolve_project_file(project_root, rel)
    if resolved:
      core_files[rel] = resolved
    elif require_generated:
      raise AssertionError(f"Missing generated core accessor file: {rel}")

  # 2. Android Compose SDK Kotlin sources + generated UpbNodeBridge / UpbNode.
  android_base = os.path.join(project_root, "client/android/compose")
  android_sdk_dir = os.path.join(android_base, "sdk/src")
  android_files: dict[str, str] = {}
  if os.path.isdir(android_sdk_dir):
    for root, _, names in os.walk(android_sdk_dir):
      for name in names:
        if name.endswith(".kt"):
          full = os.path.join(root, name)
          rel = os.path.relpath(full, android_base).replace(os.sep, "/")
          android_files[rel] = full
  for gen_rel in (
      "sdk/src/com/google/aetherux/render/UpbNodeBridge.kt",
      "sdk/src/com/google/aetherux/render/UpbNode.kt",
  ):
    resolved = resolve_project_file(
        project_root, f"client/android/compose/{gen_rel}"
    )
    if resolved:
      android_files[gen_rel] = resolved
    elif require_generated:
      raise AssertionError(
          "Missing generated Android accessor:"
          f" client/android/compose/{gen_rel}"
      )

  # 3. iOS SwiftUI SDK Swift sources + generated UpbNodeBridge / UpbNode.
  ios_sdk_dir = os.path.join(project_root, "client/ios/swiftui/sdk")
  ios_files: dict[str, str] = {}
  if os.path.isdir(ios_sdk_dir):
    for name in sorted(os.listdir(ios_sdk_dir)):
      full = os.path.join(ios_sdk_dir, name)
      if name.endswith(".swift") and os.path.isfile(full):
        ios_files[f"sdk/{name}"] = full
  for gen_rel in ("sdk/UpbNodeBridge.swift", "sdk/UpbNode.swift"):
    resolved = resolve_project_file(
        project_root, f"client/ios/swiftui/{gen_rel}"
    )
    if resolved:
      ios_files[gen_rel] = resolved
    elif require_generated:
      raise AssertionError(
          f"Missing generated iOS accessor: client/ios/swiftui/{gen_rel}"
      )

  # 4. Flutter Dart SDK sources (`client/flutter/sdk/lib/**/*.dart`).
  flutter_base = os.path.join(project_root, "client/flutter/sdk")
  flutter_lib_dir = os.path.join(flutter_base, "lib")
  flutter_files: dict[str, str] = {}
  if os.path.isdir(flutter_lib_dir):
    for root, _, names in os.walk(flutter_lib_dir):
      for name in names:
        if name.endswith(".dart"):
          full = os.path.join(root, name)
          rel = os.path.relpath(full, flutter_base).replace(os.sep, "/")
          flutter_files[rel] = full

  return {
      "core_rust_sources": _bundle_gz_stats(core_files),
      "android_sdk_sources": _bundle_gz_stats(android_files),
      "ios_sdk_sources": _bundle_gz_stats(ios_files),
      "flutter_sdk_sources": _bundle_gz_stats(flutter_files),
  }


def inspect_elf64_shared_lib(data: bytes) -> dict[str, Any]:
  """Parses ELF64 headers, section names, and exported `.dynsym` symbols."""
  if len(data) < 64 or data[:4] != b"\x7fELF":
    raise ValueError("Not a valid ELF64 binary")
  ei_class = data[4]
  ei_data = data[5]
  if ei_class != 2 or ei_data != 1:
    raise ValueError(
        f"Unsupported ELF class/endianness: class={ei_class}, data={ei_data}"
    )
  ehdr_fields = struct.unpack_from("<HHIQQQIHHHHHH", data, 16)
  e_machine = ehdr_fields[1]
  e_shoff = ehdr_fields[5]
  e_shentsize = ehdr_fields[10]
  e_shnum = ehdr_fields[11]
  e_shstrndx = ehdr_fields[12]

  sections: list[tuple[str, int, int, int, int, int]] = []
  shstr = b""
  if e_shoff and e_shnum and e_shstrndx < e_shnum:
    shstr_hdr_off = e_shoff + e_shstrndx * e_shentsize
    shstr_fields = struct.unpack_from("<IIQQQQIIQQ", data, shstr_hdr_off)
    shstr_off, shstr_size = shstr_fields[4], shstr_fields[5]
    shstr = data[shstr_off : shstr_off + shstr_size]

  for idx in range(e_shnum):
    hdr_off = e_shoff + idx * e_shentsize
    sh_fields = struct.unpack_from("<IIQQQQIIQQ", data, hdr_off)
    sh_name = sh_fields[0]
    sh_type = sh_fields[1]
    sh_offset = sh_fields[4]
    sh_size = sh_fields[5]
    sh_link = sh_fields[6]
    sh_entsize = sh_fields[9]
    end = shstr.find(b"\x00", sh_name)
    sec_name = (
        shstr[sh_name:end].decode("utf-8", errors="replace")
        if end != -1
        else ""
    )
    sections.append(
        (sec_name, sh_type, sh_offset, sh_size, sh_link, sh_entsize)
    )

  exported_symbols: list[str] = []
  for _, sh_type, sh_offset, sh_size, sh_link, sh_entsize in sections:
    # SHT_DYNSYM == 11
    if sh_type == 11 and sh_entsize >= 24 and 0 <= sh_link < len(sections):
      _, _, str_off, str_size, _, _ = sections[sh_link]
      dynstr = data[str_off : str_off + str_size]
      count = sh_size // sh_entsize
      for sym_idx in range(count):
        sym_fields = struct.unpack_from(
            "<IBBHQQ", data, sh_offset + sym_idx * sh_entsize
        )
        st_name, st_info, st_shndx = sym_fields[0], sym_fields[1], sym_fields[3]
        st_bind = st_info >> 4
        # Defined (st_shndx != 0) GLOBAL (1) or WEAK (2) symbol.
        if st_shndx != 0 and st_bind in (1, 2):
          end = dynstr.find(b"\x00", st_name)
          sym = (
              dynstr[st_name:end].decode("utf-8", errors="replace")
              if end != -1
              else ""
          )
          if (
              sym
              and sym not in _LINKER_STD_SYMBOLS
              and not sym.startswith(("__start_", "__stop_"))
          ):
            exported_symbols.append(sym)

  return {
      "e_machine": e_machine,
      "sections": sorted({s[0] for s in sections if s[0]}),
      "exported_symbols": sorted(set(exported_symbols)),
  }


def inspect_ar_archive_members(path: str) -> list[str]:
  """Lists member filenames inside a Unix/BSD `.a` static archive."""
  members: list[str] = []
  with open(path, "rb") as f:
    magic = f.read(8)
    if magic != b"!<arch>\n":
      raise ValueError(f"{path}: not a standard `!<arch>` archive")
    gnu_strtab = b""
    while True:
      hdr = f.read(60)
      if not hdr:
        break
      if len(hdr) < 60:
        break
      raw_name = hdr[0:16].decode("latin1")
      size_str = hdr[48:58].decode("ascii", errors="replace").strip()
      if not size_str.isdigit():
        break
      body_size = int(size_str)
      name = raw_name.strip()
      consumed = 0
      if name.startswith("#1/"):
        ext_len = int(name[3:])
        ext_bytes = f.read(ext_len)
        consumed = ext_len
        name = ext_bytes.rstrip(b"\x00").decode("utf-8", errors="replace")
      elif name == "//":
        gnu_strtab = f.read(body_size)
        consumed = body_size
        name = ""
      elif name.startswith("/") and name[1:].isdigit() and gnu_strtab:
        off = int(name[1:])
        end = gnu_strtab.find(b"/\n", off)
        if end == -1:
          end = gnu_strtab.find(b"\n", off)
        name = gnu_strtab[off:end].decode("utf-8", errors="replace")
      else:
        name = name.rstrip("/")
      remaining = body_size - consumed
      if remaining > 0:
        f.seek(remaining, os.SEEK_CUR)
      if body_size % 2 == 1:
        f.seek(1, os.SEEK_CUR)
      if name and name not in ("/", "__.SYMDEF", "__.SYMDEF SORTED"):
        members.append(name)
  return members


def check_two_way_ratchet(
    label: str, observed: int, expected: int, tolerance: int
) -> str | None:
  """Returns an error string if `observed` grew or shrank past `tolerance`."""
  if observed > expected + tolerance:
    delta = observed - expected
    return (
        f"{label}: grew from {expected:,} to {observed:,} bytes"
        f" (+{delta:,} B > tolerance {tolerance:,} B)"
    )
  if observed + tolerance < expected:
    delta = expected - observed
    return (
        f"{label}: shrank from {expected:,} to {observed:,} bytes"
        f" (-{delta:,} B > tolerance {tolerance:,} B); tighten"
        f" {LEDGER_REL_PATH} (and why.md if summary MB changed) to lock it in"
    )
  return None


def check_ledger_math(
    ledger: dict[str, Any], web_ledger: dict[str, Any]
) -> list[str]:
  """Verifies that `published_metrics` match the underlying byte ledgers."""
  errors: list[str] = []
  arm64 = ledger["release_arm64_ratchets"]
  pub = ledger["published_metrics"]
  rc = pub["runtime_cost"]

  # 1. Android: JNI .so (gzip-9) + R8 DEX (gzip) == summary MB.
  jni_lean_mb = round(arm64["android_jni_lean"]["gz9_bytes"] / 1_000_000, 2)
  jni_full_mb = round(arm64["android_jni_full"]["gz9_bytes"] / 1_000_000, 2)
  dex_gz_bytes = rc["android"]["sdk_dex_gz_bytes"]
  dex_mb = round(dex_gz_bytes / 1_000_000, 2)
  android_lean_mb = round(
      (arm64["android_jni_lean"]["gz9_bytes"] + dex_gz_bytes) / 1_000_000, 1
  )
  android_full_mb = round(
      (arm64["android_jni_full"]["gz9_bytes"] + dex_gz_bytes) / 1_000_000, 1
  )
  if jni_lean_mb != rc["android"]["jni_lean_mb"]:
    errors.append(
        f"android.jni_lean_mb is {rc['android']['jni_lean_mb']}, but"
        f" android_jni_lean.gz9_bytes rounds to {jni_lean_mb}"
    )
  if dex_mb != rc["android"]["sdk_dex_mb"]:
    errors.append(
        f"android.sdk_dex_mb is {rc['android']['sdk_dex_mb']}, but"
        f" sdk_dex_gz_bytes rounds to {dex_mb}"
    )
  if android_lean_mb != rc["android"]["lean_mb"]:
    errors.append(
        f"android.lean_mb is {rc['android']['lean_mb']}, expected"
        f" {android_lean_mb} from JNI ({jni_lean_mb}) + DEX ({dex_mb})"
    )
  if android_full_mb != rc["android"]["full_mb"]:
    errors.append(
        f"android.full_mb is {rc['android']['full_mb']}, expected"
        f" {android_full_mb} from JNI ({jni_full_mb}) + DEX ({dex_mb})"
    )

  # 2. iOS: compressed Rust core + -Osize Swift SDK == summary lean MB.
  ios_lean_sum = round(rc["ios"]["core_lean_mb"] + rc["ios"]["swift_sdk_mb"], 1)
  if ios_lean_sum != rc["ios"]["lean_mb"]:
    errors.append(
        f"ios.lean_mb is {rc['ios']['lean_mb']}, expected {ios_lean_sum} from"
        f" core ({rc['ios']['core_lean_mb']}) + Swift SDK"
        f" ({rc['ios']['swift_sdk_mb']})"
    )
  if rc["react_native"]["ios_lean_mb"] != rc["ios"]["lean_mb"]:
    errors.append("react_native.ios_lean_mb must equal ios.lean_mb")
  if rc["react_native"]["ios_full_mb"] != rc["ios"]["full_mb"]:
    errors.append("react_native.ios_full_mb must equal ios.full_mb")

  # 3. Flutter: FFI .so (gzip-9) + Dart widget layer == summary MB.
  ffi_lean_mb = round(arm64["flutter_ffi_lean"]["gz9_bytes"] / 1_000_000, 2)
  flutter_lean_mb = round(
      arm64["flutter_ffi_lean"]["gz9_bytes"] / 1_000_000
      + rc["flutter"]["dart_sdk_mb"],
      1,
  )
  flutter_full_mb = round(
      arm64["flutter_ffi_full"]["gz9_bytes"] / 1_000_000
      + rc["flutter"]["dart_sdk_mb"],
      1,
  )
  if ffi_lean_mb != rc["flutter"]["ffi_lean_mb"]:
    errors.append(
        f"flutter.ffi_lean_mb is {rc['flutter']['ffi_lean_mb']}, but"
        f" flutter_ffi_lean.gz9_bytes rounds to {ffi_lean_mb}"
    )
  if flutter_lean_mb != rc["flutter"]["lean_mb"]:
    errors.append(
        f"flutter.lean_mb is {rc['flutter']['lean_mb']}, expected"
        f" {flutter_lean_mb}"
    )
  if flutter_full_mb != rc["flutter"]["full_mb"]:
    errors.append(
        f"flutter.full_mb is {rc['flutter']['full_mb']}, expected"
        f" {flutter_full_mb}"
    )

  # 4. Boa JS engine savings across mobile platforms (`1.5 to 1.6 MB`).
  savings = [
      round(
          (
              arm64["android_jni_full"]["gz9_bytes"]
              - arm64["android_jni_lean"]["gz9_bytes"]
          )
          / 1_000_000,
          1,
      ),
      round(
          (
              arm64["flutter_ffi_full"]["gz9_bytes"]
              - arm64["flutter_ffi_lean"]["gz9_bytes"]
          )
          / 1_000_000,
          1,
      ),
      round(rc["ios"]["full_mb"] - rc["ios"]["lean_mb"], 1),
  ]
  if min(savings) != rc["boa_savings_mb"][0] or (
      max(savings) != rc["boa_savings_mb"][1]
  ):
    errors.append(
        f"boa_savings_mb is {rc['boa_savings_mb']}, but measured platform"
        f" deltas span [{min(savings)}, {max(savings)}]"
    )

  # 5. Web: the docs publish rounded upper bounds ("under 40 kB"), not exact
  # sizes. The exact byte ratchet lives in the web runtime's `size_ledger.json`
  # (enforced by `//client/web/runtime/plan:aether_runtime_build_test`); here
  # we only verify that every measured size stays under its published bound.
  by_name = {c["name"]: c["min_gz_bytes"] for c in web_ledger["configs"]}
  for field, cfg_name in WEB_SIZE_BOUNDS.items():
    if cfg_name not in by_name:
      errors.append(f"{WEB_LEDGER_REL_PATH}: missing config `{cfg_name}`")
      continue
    bound_kb = rc["web"][field]
    measured = by_name[cfg_name]
    if measured >= bound_kb * 1000:
      errors.append(
          f"web.{field}: `{cfg_name}` in {WEB_LEDGER_REL_PATH} is"
          f" {measured:,} B ({measured / 1000:.1f} kB), which is no longer"
          f" under the published bound of {bound_kb} kB. Either shrink the"
          f" runtime, or raise web.{field} deliberately in {LEDGER_REL_PATH}"
          f" to the next round number and update every doc that publishes"
          f" `{bound_kb} kB` (README.md, llms.txt, and index.md, why.md,"
          f" web.md, and release_packages.md in apps/aetherux/src/docs and"
          f" each locale directory)"
      )

  return errors


def _is_table_sep_line(line: str) -> bool:
  s = line.strip()
  if "|" not in s:
    return False
  cells = [c.strip() for c in s.strip("|").split("|")]
  return len(cells) >= 2 and all(
      bool(re.fullmatch(r":?-{2,}:?", c)) for c in cells
  )


def _split_row(line: str, delim: str) -> list[str]:
  s = line.strip()
  if s.startswith(delim):
    s = s[1:]
  if s.endswith(delim):
    s = s[:-1]
  return [c.strip() for c in s.split(delim)]


def parse_markdown_tables(md_text: str) -> list[dict[str, Any]]:
  """Parses GFM pipe tables (including `mdformat` `: ... :` wrapped rows)."""
  lines = md_text.splitlines()
  in_fence = False
  blocks: list[tuple[int, int]] = []
  i = 0
  while i < len(lines):
    stripped = lines[i].strip()
    if stripped.startswith("```"):
      in_fence = not in_fence
      i += 1
      continue
    if not in_fence and ("|" in stripped or stripped.startswith(":")):
      start = i
      has_sep = False
      while i < len(lines):
        cur = lines[i].strip()
        if not cur or cur.startswith("```"):
          break
        if _is_table_sep_line(cur):
          has_sep = True
        if "|" not in cur and not (cur.startswith(":") and cur.endswith(":")):
          break
        i += 1
      if has_sep:
        blocks.append((start, i))
      continue
    i += 1

  tables: list[dict[str, Any]] = []
  for start, end in blocks:
    block = lines[start:end]
    sep_idx = next(idx for idx, l in enumerate(block) if _is_table_sep_line(l))
    rows: list[list[str]] = []
    for raw in block[sep_idx + 1 :]:
      s = raw.strip()
      if s.startswith(":") and s.endswith(":") and "|" not in s:
        cont = _split_row(s, ":")
        if rows and len(cont) == len(rows[-1]):
          rows[-1] = [
              f"{prev} {extra}".strip() if extra else prev
              for prev, extra in zip(rows[-1], cont)
          ]
      elif "|" in s:
        rows.append(_split_row(s, "|"))
    tables.append({"start_line": start, "end_line": end, "rows": rows})
  return tables


def _extract_nums(text: str) -> list[str]:
  # Strip backticked identifiers containing digits like `390x844`? Table cells
  # hold pure metric numbers (`2.6 MB (4.2 MB with JS)`, `95.4% to 96.3%`).
  return re.findall(r"\d+(?:\.\d+)?", text)


def _fmt_num(val: int | float) -> str:
  if isinstance(val, int):
    return str(val)
  # Preserve `.0` when explicitly float (e.g., `2.0`, `4.0`, `5.0`, `16.0`).
  return f"{val:.2f}".rstrip("0") if round(val, 1) != val else f"{val:.1f}"


def _discover_doc_locales(docs_dir: str, filename: str) -> dict[str, str]:
  found: dict[str, str] = {}
  en_path = os.path.join(docs_dir, filename)
  if os.path.isfile(en_path):
    found["en"] = en_path
  for entry in sorted(os.listdir(docs_dir)):
    sub = os.path.join(docs_dir, entry)
    cand = os.path.join(sub, filename)
    if os.path.isdir(sub) and os.path.isfile(cand):
      found[entry] = cand
  return found


def check_docs_sync(project_root: str, ledger: dict[str, Any]) -> list[str]:
  """Verifies `why.md` and `react_native.md` across English and all locales."""
  errors: list[str] = []
  docs_dir = os.path.join(project_root, "apps/aetherux/src/docs")
  if not os.path.isdir(docs_dir):
    return [f"Missing docs directory: {docs_dir}"]

  why_files = _discover_doc_locales(docs_dir, "why.md")
  rn_files = _discover_doc_locales(docs_dir, "react_native.md")
  for loc in _REQUIRED_DOC_LOCALES:
    if loc not in why_files:
      errors.append(f"Missing localized why.md for locale `{loc}`")
    if loc not in rn_files:
      errors.append(f"Missing localized react_native.md for locale `{loc}`")

  pub = ledger["published_metrics"]
  cg = pub["codegen"]
  al = pub["agent_loop"]
  rc = pub["runtime_cost"]

  expected_codegen_rows = [
      (
          "Compose",
          [
              [str(cg["compose"]["no_guide_pct"])],
              [str(cg["compose"]["with_guide_pct"])],
              [str(cg["compose"]["after_repair_pct"])],
              [
                  _fmt_num(cg["compose"]["similarity_pct"][0]),
                  _fmt_num(cg["compose"]["similarity_pct"][1]),
              ],
          ],
      ),
      (
          "SwiftUI",
          [
              [str(cg["swiftui"]["no_guide_pct"])],
              [str(cg["swiftui"]["with_guide_pct"])],
              [str(cg["swiftui"]["after_repair_pct"])],
              [
                  _fmt_num(cg["swiftui"]["similarity_pct"][0]),
                  _fmt_num(cg["swiftui"]["similarity_pct"][1]),
              ],
          ],
      ),
      (
          "JSX",
          [
              [str(cg["jsx"]["no_guide_pct"])],
              [str(cg["jsx"]["with_guide_pct"])],
              [str(cg["jsx"]["after_repair_pct"])],
              [
                  _fmt_num(cg["jsx"]["similarity_pct"][0]),
                  _fmt_num(cg["jsx"]["similarity_pct"][1]),
              ],
          ],
      ),
      (
          "Flutter",
          [
              [str(cg["flutter"]["no_guide_pct"])],
              [str(cg["flutter"]["with_guide_pct"])],
              [str(cg["flutter"]["after_repair_pct"])],
              [
                  _fmt_num(cg["flutter"]["similarity_pct"][0]),
                  _fmt_num(cg["flutter"]["similarity_pct"][1]),
              ],
          ],
      ),
  ]

  expected_agent_rows = [
      (
          [[str(x) for x in al["compile_ms"]]],
          [[_fmt_num(x) for x in al["platform_compile_s"]]],
      ),
      (
          [[str(x) for x in al["render_ms"]]],
          [[_fmt_num(x) for x in al["platform_render_s"]]],
      ),
      (
          [[*(str(x) for x in al["fix_loop_ms"]), "0"]],
          [
              [_fmt_num(al["platform_fix_s"]), "1"],
              # Languages such as Arabic express "1 model turn" with a singular
              # noun (`جولة نموذج واحدة`) rather than the digit `1`.
              [_fmt_num(al["platform_fix_s"])],
          ],
      ),
  ]

  expected_runtime_rows = [
      # Row 0: Size added (Android, iOS, Web, Flutter)
      [
          [
              _fmt_num(rc["android"]["lean_mb"]),
              _fmt_num(rc["android"]["full_mb"]),
          ],
          [_fmt_num(rc["ios"]["lean_mb"]), _fmt_num(rc["ios"]["full_mb"])],
          [
              str(rc["web"]["core_only_max_kb"]),
              str(rc["web"]["standard_spa_max_kb"]),
          ],
          [
              _fmt_num(rc["flutter"]["lean_mb"]),
              _fmt_num(rc["flutter"]["full_mb"]),
          ],
      ],
      # Row 1: Cold start (Android, iOS, Web, Flutter)
      [
          [str(x) for x in rc["android"]["cold_start_ms"]],
          [str(x) for x in rc["ios"]["cold_start_ms"]],
          [str(x) for x in rc["web"]["cold_start_ms"]],
          [
              str(rc["flutter"]["cold_start_ms"]),
              str(rc["flutter"]["warm_start_ms"]),
          ],
      ],
  ]

  agent_prose_tokens = [
      *(f"{_fmt_num(x)}" for x in al["dialect_compile_ms"]),
      *(f"{_fmt_num(x)}" for x in al["warm_render_ms"]),
      *(str(x) for x in al["cold_cli_compile_ms"]),
      *(str(x) for x in al["cold_cli_render_ms"]),
      *(str(x) for x in al["counter_fix_loop_ms"]),
      "02_interactive_states",
      "390x844",
  ]

  runtime_prose_tokens = [
      _fmt_num(rc["android"]["jni_lean_mb"]),
      _fmt_num(rc["android"]["sdk_dex_mb"]),
      str(rc["android"]["warm_median_ms"]),
      _fmt_num(rc["ios"]["core_lean_mb"]),
      _fmt_num(rc["ios"]["swift_sdk_mb"]),
      "-Osize",
      *(f"`{rc['web'][field]} kB`" for field in WEB_SIZE_BOUNDS),
      *(str(x) for x in rc["web"]["dom_interactive_ms"]),
      _fmt_num(rc["flutter"]["ffi_lean_mb"]),
      _fmt_num(rc["flutter"]["dart_sdk_mb"]),
      _fmt_num(rc["flutter"]["search_dashboard_warm_ms"]),
      *(_fmt_num(x) for x in rc["boa_savings_mb"]),
      _fmt_num(rc["react_native"]["android_lean_mb"]),
      _fmt_num(rc["react_native"]["android_full_mb"]),
      _fmt_num(rc["react_native"]["ios_lean_mb"]),
      _fmt_num(rc["react_native"]["ios_full_mb"]),
  ]

  for loc, path in sorted(why_files.items()):
    rel = os.path.relpath(path, project_root).replace(os.sep, "/")
    with open(path, "r", encoding="utf-8") as f:
      text = f.read()
    lines = text.splitlines()
    tables = parse_markdown_tables(text)
    if len(tables) < 5:
      errors.append(f"{rel}: expected at least 5 tables, found {len(tables)}")
      continue

    if cg["model"] not in text:
      errors.append(f"{rel}: missing codegen model `{cg['model']}`")

    codegen_tbl, agent_tbl, runtime_tbl = tables[-3], tables[-2], tables[-1]

    # Check Code generation table.
    if len(codegen_tbl["rows"]) != 4:
      errors.append(
          f"{rel}: codegen table has {len(codegen_tbl['rows'])} rows, expected"
          " 4"
      )
    else:
      for row_idx, (dialect, exp_cols) in enumerate(expected_codegen_rows):
        row = codegen_tbl["rows"][row_idx]
        if len(row) != 5 or dialect not in row[0]:
          errors.append(
              f"{rel}: codegen row {row_idx} expected `{dialect}`, got {row!r}"
          )
          continue
        for col_offset, exp_nums in enumerate(exp_cols, start=1):
          got_nums = _extract_nums(row[col_offset])
          if got_nums != exp_nums:
            errors.append(
                f"{rel}: codegen `{dialect}` col {col_offset} has numbers"
                f" {got_nums}, expected {exp_nums} (cell: {row[col_offset]!r})"
            )

    # Check Agent loop speed table.
    if len(agent_tbl["rows"]) != 3:
      errors.append(
          f"{rel}: agent loop table has {len(agent_tbl['rows'])} rows, expected"
          " 3"
      )
    else:
      for row_idx, (exp_aether, exp_plat) in enumerate(expected_agent_rows):
        row = agent_tbl["rows"][row_idx]
        if len(row) != 3:
          errors.append(
              f"{rel}: agent loop row {row_idx} expected 3 cols, got {row!r}"
          )
          continue
        got_aether = _extract_nums(row[1])
        got_plat = _extract_nums(row[2])
        if got_aether not in exp_aether:
          errors.append(
              f"{rel}: agent loop row {row_idx} Aether col has {got_aether},"
              f" expected {exp_aether[0]} (cell: {row[1]!r})"
          )
        if got_plat not in exp_plat:
          errors.append(
              f"{rel}: agent loop row {row_idx} platform col has {got_plat},"
              f" expected {exp_plat[0]} (cell: {row[2]!r})"
          )

    # Check Runtime cost table.
    if len(runtime_tbl["rows"]) != 2:
      errors.append(
          f"{rel}: runtime cost table has {len(runtime_tbl['rows'])} rows,"
          " expected 2"
      )
    else:
      for row_idx, exp_cols in enumerate(expected_runtime_rows):
        row = runtime_tbl["rows"][row_idx]
        if len(row) != 5:
          errors.append(
              f"{rel}: runtime cost row {row_idx} expected 5 cols, got {row!r}"
          )
          continue
        for col_offset, exp_nums in enumerate(exp_cols, start=1):
          got_nums = _extract_nums(row[col_offset])
          if got_nums != exp_nums:
            errors.append(
                f"{rel}: runtime cost row {row_idx} col {col_offset} has"
                f" numbers {got_nums}, expected {exp_nums} (cell:"
                f" {row[col_offset]!r})"
            )

    # Check prose breakdown bullets under Agent loop speed and Runtime cost.
    agent_prose = "\n".join(
        lines[agent_tbl["end_line"] : runtime_tbl["start_line"]]
    )
    runtime_prose = "\n".join(lines[runtime_tbl["end_line"] :])
    for tok in agent_prose_tokens:
      if tok not in agent_prose:
        errors.append(
            f"{rel}: agent loop notes missing `{tok}` (locale `{loc}` drifted)"
        )
    for tok in runtime_prose_tokens:
      if tok not in runtime_prose:
        errors.append(
            f"{rel}: runtime cost notes missing `{tok}` (locale `{loc}`"
            " drifted)"
        )

  for loc, path in sorted(rn_files.items()):
    rel = os.path.relpath(path, project_root).replace(os.sep, "/")
    with open(path, "r", encoding="utf-8") as f:
      rn_text = f.read()
    if "--lean" not in rn_text:
      errors.append(
          f"{rel}: missing `--lean` documentation in React Native guide"
          f" (locale `{loc}`)"
      )

  compile_range = f"{al['compile_ms'][0]} to {al['compile_ms'][1]} ms"
  render_range = f"{al['render_ms'][0]} to {al['render_ms'][1]} ms"
  fix_range = f"{al['fix_loop_ms'][0]} to {al['fix_loop_ms'][1]} ms"
  lean_mbs = (
      rc["android"]["lean_mb"],
      rc["ios"]["lean_mb"],
      rc["flutter"]["lean_mb"],
  )
  mobile_lean_range = (
      f"{_fmt_num(min(lean_mbs))} to {_fmt_num(max(lean_mbs))} MB"
  )
  web_core_bound = f"`{rc['web']['core_only_max_kb']} kB`"
  web_spa_bound = f"`{rc['web']['standard_spa_max_kb']} kB`"

  companion_doc_tokens: tuple[tuple[str, tuple[str, ...]], ...] = (
      (
          "README.md",
          (
              compile_range,
              render_range,
              fix_range,
              mobile_lean_range,
              web_core_bound,
              web_spa_bound,
          ),
      ),
      (
          "packaging/npm/README.md",
          (compile_range, render_range, fix_range),
      ),
      (
          "llms.txt",
          (
              compile_range,
              render_range,
              fix_range,
              mobile_lean_range,
              web_core_bound,
              web_spa_bound,
          ),
      ),
      (
          "apps/aetherux/src/docs/android.md",
          (
              f"{_fmt_num(rc['android']['lean_mb'])} MB",
              f"{_fmt_num(rc['android']['full_mb'])} MB",
          ),
      ),
      (
          "apps/aetherux/src/docs/ios.md",
          (
              f"{_fmt_num(rc['ios']['lean_mb'])} MB",
              f"{_fmt_num(rc['ios']['full_mb'])} MB",
          ),
      ),
      (
          "apps/aetherux/src/docs/flutter.md",
          (
              f"{_fmt_num(rc['flutter']['lean_mb'])} MB",
              f"{_fmt_num(rc['flutter']['full_mb'])} MB",
          ),
      ),
  )
  for rel_doc, expected_tokens in companion_doc_tokens:
    resolved_doc = resolve_project_file(project_root, rel_doc)
    if not resolved_doc:
      errors.append(f"Missing companion doc for metric sync check: {rel_doc}")
      continue
    with open(resolved_doc, "r", encoding="utf-8") as f:
      doc_text = f.read()
    for tok in expected_tokens:
      if tok not in doc_text:
        errors.append(
            f"{rel_doc}: missing expected benchmark metric `{tok}` from"
            f" {LEDGER_REL_PATH}"
        )

  # Web runtime size bounds, in English and every locale directory.
  for filename, fields in _WEB_BOUND_DOCS:
    for loc, path in sorted(_discover_doc_locales(docs_dir, filename).items()):
      rel = os.path.relpath(path, project_root).replace(os.sep, "/")
      with open(path, "r", encoding="utf-8") as f:
        doc_text = f.read()
      for field in fields:
        tok = f"`{rc['web'][field]} kB`"
        if tok not in doc_text:
          errors.append(
              f"{rel}: missing web size bound {tok} (web.{field} in"
              f" {LEDGER_REL_PATH}; locale `{loc}` drifted)"
          )

  return errors


def check_build_size_guards(
    project_root: str, ledger: dict[str, Any]
) -> list[str]:
  """Verifies binary-shrinking flags and core crate dependency allowlists."""
  errors: list[str] = []

  required_snippets: list[tuple[str, tuple[str, ...]]] = [
      (
          "client/core/android/BUILD",
          (
              "-Wl,--version-script=",
              "-Wl,--gc-sections",
              "-Wl,--icf=all",
              "-Wl,--exclude-libs,ALL",
              "-Wl,--no-eh-frame-hdr",
              "-Wl,--strip-all",
              "-Ccodegen-units=1",
              "-Cstrip=symbols",
              "-Cpanic=abort",
              "-Cforce-unwind-tables=no",
          ),
      ),
      (
          "client/core/flutter/BUILD",
          (
              "{ global: c_*; local: *; };",
              "-Wl,--gc-sections",
              "-Wl,--icf=all",
              "-Wl,--exclude-libs,ALL",
              "-Wl,--no-eh-frame-hdr",
              "-Wl,--strip-all",
              "-Ccodegen-units=1",
              "-Cstrip=symbols",
              "-Cpanic=abort",
              "-Cforce-unwind-tables=no",
          ),
      ),
      (
          "client/core/ios/BUILD",
          (
              "-Cstrip=symbols",
              "swift.opt_uses_osize",
              "srcs = _IOS_CORE_PROD_SRCS",
          ),
      ),
      (
          "client/ios/swiftui/BUILD",
          ("swift.opt_uses_osize",),
      ),
      (
          "defs.bzl",
          (
              "_BUILD_TIME_ARCHIVE_PREFIXES",
              "libuniffi_bindgen-",
              "libtokio-",
              "libclap-",
          ),
      ),
      (
          "client/android/compose/proguard-rules.pro",
          (
              (
                  "-if class"
                  " com.google.mlkit.vision.codescanner.GmsBarcodeScanning"
              ),
              "-if class androidx.camera.lifecycle.ProcessCameraProvider",
          ),
      ),
      (
          "bindings/react_native/AetherReactNative.podspec",
          ('"SWIFT_OPTIMIZATION_LEVEL[config=Release]" => "-Osize"',),
      ),
      (
          "bindings/react_native/scripts/stage_native_sdk.py",
          ('"-c"', '"opt"', '"--lean"'),
      ),
      (
          "bindings/react_native/example/setup.sh",
          ("enableProguardInReleaseBuilds = true",),
      ),
  ]

  for rel_path, tokens in required_snippets:
    text = _require_text(project_root, rel_path)
    for tok in tokens:
      if tok not in text:
        errors.append(f"{rel_path}: missing required binary-size guard `{tok}`")

  observed_deps = collect_core_dependency_lists(project_root)
  expected_deps = ledger["core_dependency_allowlists"]
  for key, obs in sorted(observed_deps.items()):
    exp = sorted(expected_deps.get(key, []))
    if obs != exp:
      added = [d for d in obs if d not in exp]
      removed = [d for d in exp if d not in obs]
      errors.append(
          f"{key} changed (added={added}, removed={removed}); review mobile"
          " binary size impact (`python3 tools/check_runtime_sizes.py"
          f" --measure-release`) and update {LEDGER_REL_PATH}"
      )

  return errors


def check_source_bundle_ratchets(
    project_root: str,
    ledger: dict[str, Any],
    require_generated: bool = True,
) -> list[str]:
  """Checks two-way `gzip -9` ratchets over core and platform SDK sources."""
  errors: list[str] = []
  measured = measure_source_bundles(
      project_root, require_generated=require_generated
  )
  ratchets = ledger["source_bundle_ratchets"]
  for name, spec in sorted(ratchets.items()):
    obs = measured[name]
    if obs["file_count"] < spec["min_files"]:
      errors.append(
          f"{name}: found only {obs['file_count']} files (expected >="
          f" {spec['min_files']})"
      )
      continue
    # Only enforce the tight two-way byte ratchet when generated accessors are
    # included (`require_generated=True`), otherwise enforce the upper ceiling.
    if require_generated:
      err = check_two_way_ratchet(
          f"{name}.raw_bytes",
          obs["raw_bytes"],
          spec["raw_bytes"],
          spec["tolerance_bytes"],
      )
      if err:
        errors.append(err)
    elif obs["raw_bytes"] > spec["raw_bytes"] + spec["tolerance_bytes"]:
      errors.append(
          f"{name}.raw_bytes: {obs['raw_bytes']:,} B exceeds ceiling"
          f" {spec['raw_bytes'] + spec['tolerance_bytes']:,} B"
      )
  return errors


def validate_release_elf(
    label: str, data: bytes, spec: dict[str, Any]
) -> list[str]:
  """Validates `arm64` ELF byte ratchets, sections, and exported symbols."""
  errors: list[str] = []
  raw = len(data)
  gz = gz9_size(data)
  raw_err = check_two_way_ratchet(
      f"{label}.raw_bytes", raw, spec["raw_bytes"], spec["raw_tolerance_bytes"]
  )
  if raw_err:
    errors.append(raw_err)
  gz_err = check_two_way_ratchet(
      f"{label}.gz9_bytes", gz, spec["gz9_bytes"], spec["gz9_tolerance_bytes"]
  )
  if gz_err:
    errors.append(gz_err)

  info = inspect_elf64_shared_lib(data)
  if info["e_machine"] != EM_AARCH64:
    errors.append(
        f"{label}: expected arm64 ELF (e_machine={EM_AARCH64}), got"
        f" {info['e_machine']}"
    )
  if ".eh_frame_hdr" in info["sections"]:
    errors.append(
        f"{label}: contains `.eh_frame_hdr` section; unwind tables leaked into"
        " panic=abort release binary"
    )
  export_mode = spec.get("export_policy")
  if export_mode == "jni_onload_only":
    unexpected = [s for s in info["exported_symbols"] if s != "JNI_OnLoad"]
    if unexpected or "JNI_OnLoad" not in info["exported_symbols"]:
      errors.append(
          f"{label}: expected only `JNI_OnLoad` in `.dynsym`, got"
          f" {info['exported_symbols'][:15]}"
      )
  elif export_mode == "c_prefix_only":
    unexpected = [s for s in info["exported_symbols"] if not s.startswith("c_")]
    if unexpected or not info["exported_symbols"]:
      errors.append(
          f"{label}: expected only `c_*` symbols in `.dynsym`, got unexpected"
          f" {unexpected[:15]}"
      )
  return errors


def check_shared_libraries(
    project_root: str,
    ledger: dict[str, Any],
    require_libs: bool = False,
    require_release_arm64: bool = False,
    explicit_dirs: dict[str, str] | None = None,
) -> list[str]:
  """Verifies built `.so` and `.a` artifacts (host `x86_64` or `arm64`)."""
  errors: list[str] = []
  so_targets = {
      "android_jni_lean": (
          "AETHER_JNI_LEAN_SO",
          "client/core/android/libaether_client_core_shared_lean.so",
      ),
      "android_jni_full": (
          "AETHER_JNI_FULL_SO",
          "client/core/android/libaether_client_core_shared.so",
      ),
      "flutter_ffi_lean": (
          "AETHER_FLUTTER_LEAN_SO",
          "client/core/flutter/libaether_client_core_flutter_lean.so",
      ),
      "flutter_ffi_full": (
          "AETHER_FLUTTER_FULL_SO",
          "client/core/flutter/libaether_client_core_flutter.so",
      ),
  }

  loaded: dict[str, tuple[bytes, dict[str, Any]]] = {}
  for name, (env_var, rel_path) in so_targets.items():
    resolved = None
    if explicit_dirs and name in explicit_dirs:
      resolved = explicit_dirs[name]
    else:
      env_val = os.environ.get(env_var)
      if env_val:
        if os.path.isfile(env_val):
          resolved = env_val
        else:
          srcdir = os.environ.get("TEST_SRCDIR", "")
          ws = os.environ.get("TEST_WORKSPACE", "")
          cand = os.path.join(srcdir, ws, env_val) if srcdir else ""
          if cand and os.path.isfile(cand):
            resolved = cand
      if not resolved:
        staged = resolve_project_file(
            project_root, f"tools/staged_libs/{os.path.basename(rel_path)}"
        )
        resolved = staged or resolve_project_file(project_root, rel_path)
    if not resolved or not os.path.isfile(resolved):
      if require_libs or require_release_arm64:
        errors.append(f"Missing shared library `{name}` ({rel_path})")
      continue
    with open(resolved, "rb") as f:
      data = f.read()
    loaded[name] = (data, inspect_elf64_shared_lib(data))

  if not loaded:
    return errors

  arm64_specs = ledger["release_arm64_ratchets"]
  host_specs = ledger["host_shared_lib_ratchets"]

  for name, (data, info) in sorted(loaded.items()):
    if info["e_machine"] == EM_AARCH64 or require_release_arm64:
      errors.extend(validate_release_elf(name, data, arm64_specs[name]))
    elif info["e_machine"] == EM_X86_64:
      gz = gz9_size(data)
      ceiling = host_specs["max_gz9_bytes"][name]
      if gz > ceiling:
        errors.append(
            f"{name} (host x86_64): {gz:,} B gzipped exceeds ceiling"
            f" {ceiling:,} B"
        )

  # On both x86_64 and arm64, verify lean omits Boa compared to full.
  min_savings = host_specs["lean_vs_full_min_savings_gz_bytes"]
  for lean_key, full_key in (
      ("android_jni_lean", "android_jni_full"),
      ("flutter_ffi_lean", "flutter_ffi_full"),
  ):
    if lean_key in loaded and full_key in loaded:
      lean_data, _ = loaded[lean_key]
      full_data, _ = loaded[full_key]
      savings = gz9_size(full_data) - gz9_size(lean_data)
      if savings < min_savings:
        errors.append(
            f"{lean_key} vs {full_key}: lean saved only {savings:,} B"
            f" compressed (expected >= {min_savings:,} B; check that"
            " `boa_engine` is not linked into lean)"
        )

  # Check iOS `.a` archives if explicitly supplied or required.
  ios_targets = {
      "ios_core_archive_lean": (
          "client/core/ios/libaether_client_core_shared_lean.a"
      ),
      "ios_core_archive_full": "client/core/ios/libaether_client_core_shared.a",
  }
  for name, rel_path in ios_targets.items():
    resolved = (
        explicit_dirs.get(name)
        if explicit_dirs and name in explicit_dirs
        else None
    )
    if not resolved or not os.path.isfile(resolved):
      if (
          require_release_arm64
          and explicit_dirs
          and "ios_required" in explicit_dirs
      ):
        errors.append(f"Missing iOS archive `{name}` ({rel_path})")
      continue
    raw = os.path.getsize(resolved)
    spec = arm64_specs[name]
    raw_err = check_two_way_ratchet(
        f"{name}.raw_bytes",
        raw,
        spec["raw_bytes"],
        spec["raw_tolerance_bytes"],
    )
    if raw_err:
      errors.append(raw_err)
    members = inspect_ar_archive_members(resolved)
    leaked = [
        m
        for m in members
        if any(p in m for p in _FORBIDDEN_IOS_ARCHIVE_PREFIXES)
    ]
    if leaked:
      errors.append(
          f"{name}: build-time CLI archive objects leaked into `{rel_path}`:"
          f" {leaked[:8]}"
      )

  return errors


def _detect_bazel_command(project_root: str) -> tuple[list[str], str, str]:
  """Returns `(bazel_argv_prefix, cwd, label_prefix)` for release builds."""
  override = os.environ.get("AETHER_BAZEL_BIN")
  # Check if `project_root` sits inside a parent workspace with `WORKSPACE`.
  curr = os.path.dirname(project_root)
  ws_root = None
  while curr and curr != os.path.dirname(curr):
    if os.path.isfile(os.path.join(curr, "WORKSPACE")):
      ws_root = curr
      break
    curr = os.path.dirname(curr)

  if ws_root:
    rel_pkg = os.path.relpath(project_root, ws_root).replace(os.sep, "/")
    tool = (
        override or shutil.which("bazelisk") or shutil.which("bazel") or "bazel"
    )
    return ([tool], ws_root, f"//{rel_pkg}/")

  tool = (
      override or shutil.which("bazelisk") or shutil.which("bazel") or "bazel"
  )
  return ([tool], project_root, "//")


def _locate_built_output(
    ws_root: str,
    label_prefix: str,
    rel_target_file: str,
    config_hints: tuple[str, ...],
) -> str | None:
  """Finds a built output file across `*-out/<config>/bin` directories."""
  pkg_prefix = label_prefix.lstrip("/")
  for out_dir_name in os.listdir(ws_root):
    if not out_dir_name.endswith("-out"):
      continue
    out_base = os.path.join(ws_root, out_dir_name)
    if not os.path.isdir(out_base):
      continue
    for cfg in config_hints:
      cand = os.path.join(out_base, cfg, "bin", pkg_prefix, rel_target_file)
      if os.path.isfile(cand):
        return cand
  return None


def build_release_artifacts(
    project_root: str, skip_build: bool = False
) -> dict[str, str]:
  """Builds `-c opt` `android_arm64` (and `ios_arm64` if supported) targets."""
  bazel_cmd, cwd, prefix = _detect_bazel_command(project_root)
  if not skip_build:
    android_targets = [
        f"{prefix}client/core/android:aether_client_core_shared_lean",
        f"{prefix}client/core/android:aether_client_core_shared",
        f"{prefix}client/core/flutter:aether_client_core_flutter_lean",
        f"{prefix}client/core/flutter:aether_client_core_flutter",
        f"{prefix}core:generate_node_accessors",
        f"{prefix}client/android/compose:generate_kotlin_node_accessors",
        f"{prefix}client/ios/swiftui:generate_swift_node_accessors",
    ]
    cmd = [
        *bazel_cmd,
        "build",
        "-c",
        "opt",
        "--config=android_arm64",
        *android_targets,
    ]
    print(f"Building Android arm64 release cores: {' '.join(cmd)}")
    subprocess.run(cmd, cwd=cwd, check=True)

  built: dict[str, str] = {}
  arm64_hints = ("arm64-v8a-opt", "android_arm64-opt")
  for key, rel in (
      (
          "android_jni_lean",
          "client/core/android/libaether_client_core_shared_lean.so",
      ),
      (
          "android_jni_full",
          "client/core/android/libaether_client_core_shared.so",
      ),
      (
          "flutter_ffi_lean",
          "client/core/flutter/libaether_client_core_flutter_lean.so",
      ),
      (
          "flutter_ffi_full",
          "client/core/flutter/libaether_client_core_flutter.so",
      ),
  ):
    found = _locate_built_output(cwd, prefix, rel, arm64_hints)
    if not found:
      raise RuntimeError(f"Could not locate built arm64 output for {rel}")
    built[key] = found

  # Build iOS arm64 static archives when the Apple/iOS config is available.
  ios_ok = False
  if skip_build:
    ios_ok = (
        _locate_built_output(
            cwd,
            prefix,
            "client/core/ios/libaether_client_core_shared_lean.a",
            ("ios_arm64-opt",),
        )
        is not None
    )
  else:
    ios_targets = [
        f"{prefix}client/core/ios:aether_client_core_archive_lean",
        f"{prefix}client/core/ios:aether_client_core_archive",
    ]
    ios_cmd = [
        *bazel_cmd,
        "build",
        "-c",
        "opt",
        "--config=ios_arm64",
        *ios_targets,
    ]
    print(f"Building iOS arm64 release archives: {' '.join(ios_cmd)}")
    ios_res = subprocess.run(ios_cmd, cwd=cwd, check=False)
    ios_ok = ios_res.returncode == 0
  if ios_ok:
    built["ios_required"] = "1"
    for key, rel in (
        (
            "ios_core_archive_lean",
            "client/core/ios/libaether_client_core_shared_lean.a",
        ),
        (
            "ios_core_archive_full",
            "client/core/ios/libaether_client_core_shared.a",
        ),
    ):
      found = _locate_built_output(cwd, prefix, rel, ("ios_arm64-opt",))
      if found:
        built[key] = found
  elif sys.platform == "darwin":
    raise RuntimeError("iOS arm64 build failed on macOS host")

  return built


def update_ledger(
    project_root: str,
    ledger_path: str,
    built_release: dict[str, str] | None = None,
) -> None:
  """Updates source bundle sizes, dep allowlists, and optional arm64 sizes."""
  ledger = load_json(ledger_path)
  ledger["core_dependency_allowlists"] = collect_core_dependency_lists(
      project_root
  )
  bundles = measure_source_bundles(project_root, require_generated=True)
  for name, stats in bundles.items():
    if name in ledger["source_bundle_ratchets"]:
      ledger["source_bundle_ratchets"][name]["raw_bytes"] = stats["raw_bytes"]

  if built_release:
    arm64 = ledger["release_arm64_ratchets"]
    for key in (
        "android_jni_lean",
        "android_jni_full",
        "flutter_ffi_lean",
        "flutter_ffi_full",
    ):
      if key in built_release:
        with open(built_release[key], "rb") as f:
          data = f.read()
        arm64[key]["raw_bytes"] = len(data)
        arm64[key]["gz9_bytes"] = gz9_size(data)
    for key in ("ios_core_archive_lean", "ios_core_archive_full"):
      if key in built_release:
        arm64[key]["raw_bytes"] = os.path.getsize(built_release[key])

  with open(ledger_path, "w", encoding="utf-8") as f:
    json.dump(ledger, f, indent=2)
    f.write("\n")
  print(f"Updated {ledger_path}")


def run_all_checks(
    project_root: str,
    require_generated: bool = True,
    require_libs: bool = False,
    require_release_arm64: bool = False,
    explicit_dirs: dict[str, str] | None = None,
) -> list[str]:
  """Runs all size-ratchet and localized doc-sync checks."""
  ledger_path = resolve_project_file(project_root, LEDGER_REL_PATH)
  if not ledger_path:
    return [f"Missing size ledger: {LEDGER_REL_PATH}"]
  web_ledger_path = resolve_project_file(project_root, WEB_LEDGER_REL_PATH)
  if not web_ledger_path:
    return [f"Missing web size ledger: {WEB_LEDGER_REL_PATH}"]

  ledger = load_json(ledger_path)
  web_ledger = load_json(web_ledger_path)

  errors: list[str] = []
  errors.extend(check_ledger_math(ledger, web_ledger))
  errors.extend(check_docs_sync(project_root, ledger))
  errors.extend(check_build_size_guards(project_root, ledger))
  errors.extend(
      check_source_bundle_ratchets(
          project_root, ledger, require_generated=require_generated
      )
  )
  errors.extend(
      check_shared_libraries(
          project_root,
          ledger,
          require_libs=require_libs,
          require_release_arm64=require_release_arm64,
          explicit_dirs=explicit_dirs,
      )
  )
  return errors


def main(argv: list[str] | None = None) -> int:
  """CLI entry point for runtime size ratchets and doc checks."""
  parser = argparse.ArgumentParser(
      description=(
          "Verify Aether runtime binary size ratchets and localized benchmark"
          " documentation."
      )
  )
  parser.add_argument(
      "--project-root",
      default=DEFAULT_PROJECT_ROOT,
      help="Path to the Aether repository root.",
  )
  parser.add_argument(
      "--measure-release",
      action="store_true",
      help=(
          "Build `-c opt` `android_arm64` (and `ios_arm64`) artifacts and"
          " enforce release binary size ratchets."
      ),
  )
  parser.add_argument(
      "--skip-build",
      action="store_true",
      help="With `--measure-release`, inspect already-built `*-out` artifacts.",
  )
  parser.add_argument(
      "--update",
      action="store_true",
      help=f"Update `{LEDGER_REL_PATH}` with observed measurements.",
  )
  args = parser.parse_args(argv)
  project_root = os.path.abspath(args.project_root)

  built_release: dict[str, str] | None = None
  if args.measure_release:
    built_release = build_release_artifacts(
        project_root, skip_build=args.skip_build
    )

  if args.update or os.environ.get("AETHER_UPDATE_SIZE_LEDGER") == "1":
    ledger_path = os.path.join(project_root, LEDGER_REL_PATH)
    update_ledger(project_root, ledger_path, built_release=built_release)

  # Outside Bazel (`make test-web`), generated accessors may be absent until
  # `make codegen` runs; require them whenever `--measure-release` is set.
  has_all_generated = all(
      resolve_project_file(project_root, rel) is not None
      for rel in (
          "core/src/jni_node_accessors.rs",
          "core/src/c_node_accessors.rs",
          "core/src/node_shallow_copy.rs",
          "client/android/compose/sdk/src/com/google/aetherux/render/UpbNodeBridge.kt",
          "client/ios/swiftui/sdk/UpbNodeBridge.swift",
      )
  )
  errors = run_all_checks(
      project_root,
      require_generated=args.measure_release or has_all_generated,
      require_libs=args.measure_release,
      require_release_arm64=args.measure_release,
      explicit_dirs=built_release,
  )
  if errors:
    print("Runtime size ratchet / doc check FAILED:", file=sys.stderr)
    for err in errors:
      print(f"  - {err}", file=sys.stderr)
    return 1

  mode_label = (
      "release arm64 + localized docs"
      if args.measure_release
      else "source/build ratchets + localized docs"
  )
  print(f"   ✅ [PASS] Runtime size ratchets and doc checks ({mode_label})")
  return 0


if __name__ == "__main__":
  sys.exit(main())
