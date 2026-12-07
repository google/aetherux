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

"""Unit and repository tests for Aether's runtime size ratchet and doc sync."""

import copy
import importlib.util
import os
import shutil
import struct
import tempfile
import types
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_TOOLS_DIR = os.path.dirname(_THIS_DIR)
_PROJECT_ROOT = os.path.dirname(_TOOLS_DIR)


def _load_checker() -> types.ModuleType:
  module_path = os.path.join(_TOOLS_DIR, "check_runtime_sizes.py")
  spec = importlib.util.spec_from_file_location(
      "check_runtime_sizes", module_path
  )
  if spec is None or spec.loader is None:
    raise RuntimeError(f"Could not load {module_path}")
  mod = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(mod)
  return mod


checker = _load_checker()


def _make_synthetic_elf64(
    e_machine: int,
    extra_sections: tuple[str, ...] = (),
    exported_syms: tuple[str, ...] = ("JNI_OnLoad",),
) -> bytes:
  """Constructs a minimal valid ELF64 binary for unit-testing ELF hygiene."""
  # Sections:
  # 0: null
  # 1: .shstrtab
  # 2: .dynstr
  # 3: .dynsym (link=2)
  # 4..: extra_sections
  dynstr_chunks = [b"\x00"]
  sym_offsets: list[int] = []
  off = 1
  for sym in exported_syms:
    b = sym.encode("utf-8") + b"\x00"
    sym_offsets.append(off)
    dynstr_chunks.append(b)
    off += len(b)
  dynstr = b"".join(dynstr_chunks)

  # Null sym + exported GLOBAL FUNC symbols (st_info=(1<<4)|2=0x12, shndx=1).
  dynsym_entries = [b"\x00" * 24]
  for name_off in sym_offsets:
    dynsym_entries.append(
        struct.pack("<IBBHQQ", name_off, 0x12, 0, 1, 0x1000, 16)
    )
  dynsym = b"".join(dynsym_entries)

  sec_names = ["", ".shstrtab", ".dynstr", ".dynsym", *extra_sections]
  shstr_chunks: list[bytes] = []
  sec_name_offs: list[int] = []
  cur = 0
  for sname in sec_names:
    sec_name_offs.append(cur)
    b = sname.encode("utf-8") + b"\x00"
    shstr_chunks.append(b)
    cur += len(b)
  shstrtab = b"".join(shstr_chunks)

  hdr_size = 64
  shstr_off = hdr_size
  dynstr_off = shstr_off + len(shstrtab)
  dynsym_off = dynstr_off + len(dynstr)
  shoff = dynsym_off + len(dynsym)

  def _shdr(
      name_off: int,
      sh_type: int,
      data_off: int = 0,
      size: int = 0,
      link: int = 0,
      entsize: int = 0,
  ) -> bytes:
    return struct.pack(
        "<IIQQQQIIQQ",
        name_off,
        sh_type,
        0,
        0,
        data_off,
        size,
        link,
        0,
        1,
        entsize,
    )

  shdrs = [
      _shdr(sec_name_offs[0], 0),
      _shdr(sec_name_offs[1], 3, shstr_off, len(shstrtab)),
      _shdr(sec_name_offs[2], 3, dynstr_off, len(dynstr)),
      _shdr(sec_name_offs[3], 11, dynsym_off, len(dynsym), link=2, entsize=24),
  ]
  for idx in range(4, len(sec_names)):
    shdrs.append(_shdr(sec_name_offs[idx], 1))

  ident = b"\x7fELF\x02\x01\x01" + b"\x00" * 9
  ehdr = ident + struct.pack(
      "<HHIQQQIHHHHHH",
      3,  # ET_DYN
      e_machine,
      1,
      0,
      0,
      shoff,
      0,
      hdr_size,
      0,
      0,
      64,
      len(shdrs),
      1,  # e_shstrndx = .shstrtab
  )
  return ehdr + shstrtab + dynstr + dynsym + b"".join(shdrs)


class RuntimeSizeRatchetTest(unittest.TestCase):

  def setUp(self) -> None:
    super().setUp()
    ledger_path = checker.resolve_project_file(
        _PROJECT_ROOT, checker.LEDGER_REL_PATH
    )
    web_ledger_path = checker.resolve_project_file(
        _PROJECT_ROOT, checker.WEB_LEDGER_REL_PATH
    )
    self.assertIsNotNone(ledger_path, "Missing runtime_size_ledger.json")
    self.assertIsNotNone(web_ledger_path, "Missing web size_ledger.json")
    self.ledger = checker.load_json(ledger_path)
    self.web_ledger = checker.load_json(web_ledger_path)

  def test_ledger_math_matches_release_and_web_ledgers(self) -> None:
    errors = checker.check_ledger_math(self.ledger, self.web_ledger)
    self.assertEqual(errors, [], "\n".join(errors))

  def test_localized_docs_match_ledger_metrics(self) -> None:
    errors = checker.check_docs_sync(_PROJECT_ROOT, self.ledger)
    self.assertEqual(errors, [], "\n".join(errors))

  def test_build_flags_and_core_dependency_allowlists(self) -> None:
    errors = checker.check_build_size_guards(_PROJECT_ROOT, self.ledger)
    self.assertEqual(errors, [], "\n".join(errors))

  def test_source_bundle_size_ratchets(self) -> None:
    errors = checker.check_source_bundle_ratchets(
        _PROJECT_ROOT, self.ledger, require_generated=True
    )
    self.assertEqual(errors, [], "\n".join(errors))

  def test_compiled_shared_libraries_hold_ratchets(self) -> None:
    errors = checker.check_shared_libraries(
        _PROJECT_ROOT, self.ledger, require_libs=True
    )
    self.assertEqual(errors, [], "\n".join(errors))

  def test_ratchet_trips_on_growth_and_shrink(self) -> None:
    self.assertIsNone(checker.check_two_way_ratchet("core", 1050, 1000, 100))
    grew = checker.check_two_way_ratchet("core", 1200, 1000, 100)
    self.assertIsNotNone(grew)
    self.assertIn("grew from 1,000 to 1,200 bytes", grew)
    shrank = checker.check_two_way_ratchet("core", 800, 1000, 100)
    self.assertIsNotNone(shrank)
    self.assertIn("shrank from 1,000 to 800 bytes", shrank)
    self.assertIn("tighten", shrank)

  def _web_ledger_with_size(self, cfg_name: str, size: int) -> dict:
    web = copy.deepcopy(self.web_ledger)
    for cfg in web["configs"]:
      if cfg["name"] == cfg_name:
        cfg["min_gz_bytes"] = size
    return web

  def test_web_growth_under_published_bound_passes(self) -> None:
    bound_kb = self.ledger["published_metrics"]["runtime_cost"]["web"][
        "core_only_max_kb"
    ]
    web = self._web_ledger_with_size("core_only", bound_kb * 1000 - 1)
    self.assertEqual(checker.check_ledger_math(self.ledger, web), [])

  def test_web_size_crossing_published_bound_fails(self) -> None:
    bound_kb = self.ledger["published_metrics"]["runtime_cost"]["web"][
        "core_only_max_kb"
    ]
    web = self._web_ledger_with_size("core_only", bound_kb * 1000)
    errors = checker.check_ledger_math(self.ledger, web)
    self.assertEqual(len(errors), 1, errors)
    self.assertIn("web.core_only_max_kb", errors[0])
    self.assertIn(f"published bound of {bound_kb} kB", errors[0])
    self.assertIn("each locale directory", errors[0])

  def test_web_bound_missing_from_translation_detected(self) -> None:
    with tempfile.TemporaryDirectory() as tmp:
      src_docs = os.path.join(_PROJECT_ROOT, "apps/aetherux/src/docs")
      dst_docs = os.path.join(tmp, "apps/aetherux/src/docs")
      # copyfile, not copy2: Blaze's runfiles are read-only, and the copies
      # must be writable.
      shutil.copytree(src_docs, dst_docs, copy_function=shutil.copyfile)
      bound_kb = self.ledger["published_metrics"]["runtime_cost"]["web"][
          "standard_spa_max_kb"
      ]
      es_web = os.path.join(dst_docs, "es", "web.md")
      with open(es_web, "r", encoding="utf-8") as f:
        es_text = f.read()
      with open(es_web, "w", encoding="utf-8") as f:
        f.write(es_text.replace(f"`{bound_kb} kB`", "`38.0 kB`"))

      errors = checker.check_docs_sync(tmp, self.ledger)
      self.assertTrue(
          any(
              "es/web.md" in e and "web.standard_spa_max_kb" in e
              for e in errors
          ),
          f"Expected es/web.md bound drift failure, got: {errors}",
      )

  def test_localized_doc_drift_detected_in_translation(self) -> None:
    with tempfile.TemporaryDirectory() as tmp:
      src_docs = os.path.join(_PROJECT_ROOT, "apps/aetherux/src/docs")
      dst_docs = os.path.join(tmp, "apps/aetherux/src/docs")
      os.makedirs(dst_docs, exist_ok=True)
      for loc in ("", "es", "ja", "ar"):
        os.makedirs(os.path.join(dst_docs, loc), exist_ok=True)
        for fname in ("why.md", "react_native.md"):
          shutil.copyfile(
              os.path.join(src_docs, loc, fname),
              os.path.join(dst_docs, loc, fname),
          )

      # Introduce a stale number in Japanese why.md (`2.6 MB` -> `3.4 MB`).
      ja_why = os.path.join(dst_docs, "ja", "why.md")
      with open(ja_why, "r", encoding="utf-8") as f:
        ja_text = f.read()
      with open(ja_why, "w", encoding="utf-8") as f:
        f.write(ja_text.replace("2.6 MB", "3.4 MB", 1))

      errors = checker.check_docs_sync(tmp, self.ledger)
      self.assertTrue(
          any("ja/why.md" in e and "3.4" in e for e in errors),
          f"Expected ja/why.md drift failure, got: {errors}",
      )

  def test_elf64_validator_catches_unwind_tables_and_symbol_leaks(self) -> None:
    clean_jni = _make_synthetic_elf64(
        checker.EM_AARCH64, exported_syms=("JNI_OnLoad",)
    )
    spec = {
        "raw_bytes": len(clean_jni),
        "gz9_bytes": checker.gz9_size(clean_jni),
        "raw_tolerance_bytes": 64,
        "gz9_tolerance_bytes": 64,
        "export_policy": "jni_onload_only",
    }
    self.assertEqual(checker.validate_release_elf("jni", clean_jni, spec), [])

    bloated_unwind = _make_synthetic_elf64(
        checker.EM_AARCH64,
        extra_sections=(".eh_frame_hdr",),
        exported_syms=("JNI_OnLoad",),
    )
    spec["raw_bytes"] = len(bloated_unwind)
    spec["gz9_bytes"] = checker.gz9_size(bloated_unwind)
    unwind_errs = checker.validate_release_elf("jni", bloated_unwind, spec)
    self.assertTrue(any(".eh_frame_hdr" in e for e in unwind_errs))

    leaked_sym = _make_synthetic_elf64(
        checker.EM_AARCH64,
        exported_syms=("JNI_OnLoad", "rust_eh_personality"),
    )
    spec["raw_bytes"] = len(leaked_sym)
    spec["gz9_bytes"] = checker.gz9_size(leaked_sym)
    sym_errs = checker.validate_release_elf("jni", leaked_sym, spec)
    self.assertTrue(any("rust_eh_personality" in e for e in sym_errs))


if __name__ == "__main__":
  unittest.main()
