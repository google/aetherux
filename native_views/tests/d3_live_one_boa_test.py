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

"""One-Boa build-graph verification for @aether/d3-live."""

import json
import os
import re
import unittest


def _read_lines(env_key: str) -> list[str]:
  path = os.environ[env_key]
  with open(path, encoding="utf-8") as handle:
    return [line.strip() for line in handle if line.strip()]


class D3LiveOneBoaTest(unittest.TestCase):

  def test_manifest_has_zero_native_compiler_binaries_and_single_script_module(
      self,
  ):
    with open(os.environ["D3_LIVE_MANIFEST"], encoding="utf-8") as handle:
      manifest = json.load(handle)

    self.assertNotIn("maven", manifest.get("android", {}))
    self.assertNotIn("jni_libs", manifest.get("android", {}))
    self.assertNotIn("spm", manifest.get("ios", {}))

    modules = manifest.get("script_modules", [])
    self.assertEqual([m["name"] for m in modules], ["@aether/d3-live"])
    # Native Delaunay / contours kernels come from the Boa-free `d3-live` C ABI extension.
    self.assertEqual(modules[0].get("kernel_extensions"), ["d3-live"])
    self.assertEqual(
        sorted(modules[0].get("chunks", {}).keys()),
        ["behaviors", "chromatic", "data", "delaunay", "force", "geo", "hierarchy"],
    )
    self.assertEqual(
        manifest["capabilities"], {"scripts": {"props": ["code", "src"]}}
    )
    self.assertEqual(
        manifest["security"], {"untrusted": {"allow": ["scripts"]}}
    )

  def test_android_and_ios_build_graphs_add_zero_boa_or_standalone_d3_targets(
      self,
  ):
    d3_android = _read_lines("D3_LIVE_ANDROID_DEPS")
    d3_ios = _read_lines("D3_LIVE_IOS_DEPS")
    core_android = _read_lines("AETHER_CORE_ANDROID_DEPS")
    core_ios = _read_lines("AETHER_CORE_IOS_DEPS")

    forbidden_standalone = re.compile(
        r":(d3_live|d3_live_ffi|d3_live_jni|D3LiveC|D3Live)\b"
    )
    boa_target = re.compile(r"\bboa_(engine|ast|gc|parser|runtime)\b")

    for label, closure in (("android", d3_android), ("ios", d3_ios)):
      standalone_hits = [
          t
          for t in closure
          if forbidden_standalone.search(t)
          and not t.endswith(":d3_live_android")
          and not t.endswith(":d3_live_ios")
      ]
      self.assertEqual(
          standalone_hits,
          [],
          f"d3_live_{label} must not depend on standalone d3-live Rust/FFI"
          f" targets: {standalone_hits}",
      )

    self.assertEqual(
        [t for t in d3_android if boa_target.search(t)],
        [],
        "d3_live_android must not pull in Boa directly",
    )
    # The kernel extension libraries are linked, and (above) carry no Boa.
    self.assertTrue(
        any(t.endswith(":d3_live_kernels_shared") for t in d3_android),
        "d3_live_android must package the d3-live kernel extension",
    )
    self.assertTrue(
        any(t.endswith(":D3LiveKernelsC") for t in d3_ios),
        "d3_live_ios must link the d3-live kernel extension",
    )

    core_android_boa = {t for t in core_android if boa_target.search(t)}
    core_ios_boa = {t for t in core_ios if boa_target.search(t)}
    self.assertTrue(
        core_android_boa, "Expected Aether Android core to link Boa"
    )
    self.assertTrue(core_ios_boa, "Expected Aether iOS core to link Boa")

    combined_android_boa = {
        t for t in (*core_android, *d3_android) if boa_target.search(t)
    }
    combined_ios_boa = {t for t in (*core_ios, *d3_ios) if boa_target.search(t)}
    self.assertEqual(combined_android_boa, core_android_boa)
    self.assertEqual(combined_ios_boa, core_ios_boa)


if __name__ == "__main__":
  unittest.main()
