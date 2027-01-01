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

"""One-Boa build-graph and binary symbol verification for @aether/three-live."""

import json
import os
import re
import unittest


def _read_lines(env_key: str) -> list[str]:
  path = os.environ[env_key]
  with open(path, encoding="utf-8") as handle:
    return [line.strip() for line in handle if line.strip()]


def _read_bytes(env_key: str) -> bytes:
  path = os.environ[env_key]
  with open(path, "rb") as handle:
    return handle.read()


class ThreeLiveOneBoaTest(unittest.TestCase):

  def test_manifest_depends_only_on_runtime_filament_and_kernels(self):
    with open(os.environ["THREE_LIVE_MANIFEST"], encoding="utf-8") as handle:
      manifest = json.load(handle)

    maven = manifest["android"]["maven"]
    self.assertEqual(
        maven,
        [
            "com.github.google.three-live:runtime:v2.3.0",
            "com.github.google.three-live:arcore:v2.3.0",
            "com.github.google.three-live:filament:v2.3.0",
            "com.github.google.three-live:kernels:v2.3.0",
        ],
    )
    for coord in maven:
      self.assertNotIn(":compiler:", coord)

    spm_products = [entry["product"] for entry in manifest["ios"]["spm"]]
    self.assertEqual(spm_products, ["ThreeLiveRuntime", "ThreeLiveKernels"])
    self.assertNotIn("ThreeLiveCompiler", spm_products)
    self.assertNotIn("ThreeLiveCompilerNative", spm_products)

    modules = manifest.get("script_modules", [])
    self.assertEqual([m["name"] for m in modules], ["@aether/three-live"])
    self.assertEqual(modules[0]["kernel_extensions"], ["three-live"])

  def test_android_and_ios_build_graphs_contain_single_boa_from_aether_core(
      self,
  ):
    tl_android = _read_lines("THREE_LIVE_ANDROID_DEPS")
    tl_ios = _read_lines("THREE_LIVE_IOS_DEPS")
    engine_android = _read_lines("THREE_LIVE_ENGINE_ANDROID_DEPS")
    engine_ios = _read_lines("THREE_LIVE_ENGINE_IOS_DEPS")
    core_android = _read_lines("AETHER_CORE_ANDROID_DEPS")
    core_ios = _read_lines("AETHER_CORE_IOS_DEPS")

    forbidden_compiler_targets = re.compile(
        r":(three_live_compiler|three_live_compiler_shared|ThreeLiveCompiler|"
        r"ThreeLiveCompilerNative|ThreeLiveCompilerC|threelive_android)\b"
    )
    boa_target = re.compile(r"\bboa_(engine|ast|gc|parser|runtime)\b")

    # 1. Three-Live's own runtime + kernels targets on Android and iOS contain
    #    zero Boa targets and zero standalone compiler targets.
    for label, closure in (
        ("engine_android", engine_android),
        ("engine_ios", engine_ios),
    ):
      self.assertEqual(
          [t for t in closure if forbidden_compiler_targets.search(t)],
          [],
          f"{label} must not depend on standalone compiler targets",
      )
      self.assertEqual(
          [t for t in closure if boa_target.search(t)],
          [],
          f"{label} must be 100% Boa-free",
      )

    # 2. The `@aether/three-live` wrapper targets never link standalone
    #    Three-Live compilers (`three_live_android` links zero Boa directly;
    #    `three_live_ios` reaches Boa exclusively through Aether's iOS SDK).
    for label, closure in (("android", tl_android), ("ios", tl_ios)):
      compiler_hits = [
          t for t in closure if forbidden_compiler_targets.search(t)
      ]
      self.assertEqual(
          compiler_hits,
          [],
          f"three_live_{label} must not depend on standalone compiler targets:"
          f" {compiler_hits}",
      )
    self.assertEqual(
        [t for t in tl_android if boa_target.search(t)],
        [],
        "three_live_android must not pull in Boa directly",
    )

    # 3. Aether's Android and iOS core libraries carry the single shared Boa
    #    engine, and combining Aether core + `@aether/three-live` introduces
    #    zero additional Boa targets beyond Aether core's single Boa.
    core_android_boa = {t for t in core_android if boa_target.search(t)}
    core_ios_boa = {t for t in core_ios if boa_target.search(t)}
    self.assertTrue(
        core_android_boa, "Expected Aether Android core to link Boa"
    )
    self.assertTrue(core_ios_boa, "Expected Aether iOS core to link Boa")

    combined_android_boa = {
        t for t in (*core_android, *tl_android) if boa_target.search(t)
    }
    combined_ios_boa = {t for t in (*core_ios, *tl_ios) if boa_target.search(t)}
    self.assertEqual(combined_android_boa, core_android_boa)
    self.assertEqual(combined_ios_boa, core_ios_boa)

  def test_kernels_binaries_export_c_abi_v1_and_contain_zero_boa_symbols(self):
    kernels_so = _read_bytes("THREE_LIVE_KERNELS_SO")
    kernels_rlib = _read_bytes("THREE_LIVE_KERNELS_RLIB")
    core_so = _read_bytes("AETHER_CORE_SO")

    # Dynamic `.so` and static `.rlib` export the C-ABI v1 kernel entry points.
    for symbol in (
        b"three_live_kernels_table",
        b"three_live_kernels_abi_version",
        b"three_live_kernel_free",
    ):
      self.assertIn(symbol, kernels_so)
      self.assertIn(symbol, kernels_rlib)

    # Neither the Android shared library nor the static archive linked into iOS
    # `ThreeLiveKernels` contains any `boa_engine` / `boa_gc` / `boa_parser`
    # symbols, crates, or standalone `three_live_compile` FFI entry points.
    for forbidden in (
        b"boa_engine",
        b"boa_parser",
        b"boa_gc",
        b"boa_ast",
        b"three_live_compile_usdz",
        b"three_live_glb_to_usdz",
        b"Java_com_google_threelive_NativeThreeCompilerBackend",
    ):
      self.assertNotIn(forbidden, kernels_so)
      self.assertNotIn(forbidden, kernels_rlib)

    # Confirm the Aether core `.so` is non-empty and exports ScriptModules JNI
    # while containing zero `three_live_compile` symbols.
    self.assertIn(b"nativeScriptModuleCall", core_so)
    self.assertNotIn(b"three_live_compile_usdz", core_so)


if __name__ == "__main__":
  unittest.main()
