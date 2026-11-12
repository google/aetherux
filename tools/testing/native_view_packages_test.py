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

"""Tests for tools/native_view_packages.py (native_views/README.md)."""

import hashlib
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_TOOLS_DIR = os.path.dirname(_THIS_DIR)
_PROJECT_ROOT = os.path.dirname(_TOOLS_DIR)


def _load_resolver():
  # Loaded by path (like the other tools tests read their subjects) so the
  # test runs the same under Bazel and from an OSS checkout.
  spec = importlib.util.spec_from_file_location(
      "native_view_packages",
      os.path.join(_TOOLS_DIR, "native_view_packages.py"),
  )
  if spec is None or spec.loader is None:
    raise ImportError("tools/native_view_packages.py not found")
  module = importlib.util.module_from_spec(spec)
  # Registered before it runs: `dataclasses` looks the module up in `sys.modules`
  # while it builds the module's dataclasses.
  sys.modules[spec.name] = module
  spec.loader.exec_module(module)
  return module


nvp = _load_resolver()


def _write(path, content):
  os.makedirs(os.path.dirname(path), exist_ok=True)
  mode = "wb" if isinstance(content, bytes) else "w"
  with open(path, mode) as f:
    f.write(content)


def _manifest(**overrides):
  m = {
      "name": "@aether/lottie",
      "version": "1.2.3",
      "contract": "^2",
      "component": "Lottie",
      "android": {
          "sources": ["android/*.kt"],
          "register": "com.google.aetherux.views.lottie.registerLottie"
      },
      "ios": {"sources": ["ios/*.swift"], "register": "registerLottie"},
      "web": {"entry": "web/lottie_view.mjs"}
  }
  m.update(overrides)
  return m


class SemverTest(unittest.TestCase):

  def test_caret(self):
    self.assertTrue(nvp.satisfies("1.2.3", "^1.0"))
    self.assertTrue(nvp.satisfies("1.9.0", "^1.2"))
    self.assertFalse(nvp.satisfies("1.1.9", "^1.2"))
    self.assertFalse(nvp.satisfies("2.0.0", "^1.2"))
    self.assertTrue(nvp.satisfies("0.3.4", "^0.3"))
    self.assertFalse(nvp.satisfies("0.4.0", "^0.3"))
    self.assertFalse(nvp.satisfies("0.0.4", "^0.0.3"))

  def test_tilde_exact_comparators_partial(self):
    self.assertTrue(nvp.satisfies("1.2.9", "~1.2"))
    self.assertFalse(nvp.satisfies("1.3.0", "~1.2"))
    self.assertTrue(nvp.satisfies("1.2.3", "1.2.3"))
    self.assertFalse(nvp.satisfies("1.2.4", "1.2.3"))
    self.assertTrue(nvp.satisfies("2.5.0", ">=1.2 <3"))
    self.assertFalse(nvp.satisfies("3.0.0", ">=1.2 <3"))
    self.assertTrue(nvp.satisfies("1.7.0", "1"))
    self.assertTrue(nvp.satisfies("1.0.0", "*"))

  def test_contract_integer(self):
    self.assertTrue(nvp.satisfies(2, "^2"))
    self.assertFalse(nvp.satisfies(2, "^3"))
    self.assertTrue(nvp.satisfies(2, ">=1 <3"))

  def test_invalid(self):
    with self.assertRaises(nvp.PackageError):
      nvp.parse_semver("1.2")
    with self.assertRaises(nvp.PackageError):
      nvp.satisfies("1.0.0", "^x")


class ManifestValidationTest(unittest.TestCase):

  def test_valid(self):
    self.assertEqual(nvp.validate_manifest(_manifest()), [])

  def test_reports_each_problem(self):
    errors = nvp.validate_manifest({
        "name": "Lottie",
        "version": "1",
        "contract": 2,
        "component": "1bad",
        "extra": True,
        "android": {"sources": [], "bogus": 1},
        "web": {},
        "props": {
            "mode": {"type": "enum"},
            "items": {"type": "list", "items": "Missing"},
            "x": {"type": "float"},
            "p": {"type": "string", "platforms": ["tv"]}
        },
        "binaries": [{"path": "a.so", "sha256": "XYZ"}],
        "security": {"untrusted_routes": "maybe"}
    })
    joined = "\n".join(errors)
    for needle in [
        "unknown field 'extra'",
        "'name'",
        "'version'",
        "'contract'",
        "'component'",
        "android.bogus",
        "android.sources",
        "android.register",
        "web.entry",
        "props.mode: enum needs 'values'",
        "props.items: list 'items'",
        "props.x: unknown type",
        "props.p: 'platforms'",
        "binaries[0]",
        "untrusted_routes"
    ]:
      self.assertIn(needle, joined)

  def test_enum_default_and_typed_lists(self):
    m = _manifest(
        props={
            "state": {"type": "enum", "values": ["a", "b"], "default": "c"},
            "overrides": {"type": "list", "items": "Override"}
        },
        types={"Override": {"keyPath": {"type": "list", "items": "string"}}},
    )
    errors = nvp.validate_manifest(m)
    self.assertEqual(len(errors), 1)
    self.assertIn("default 'c'", errors[0])


class _TempDirTest(unittest.TestCase):

  def setUp(self):
    super().setUp()
    self.tmp = tempfile.mkdtemp()
    self.addCleanup(shutil.rmtree, self.tmp)
    self.first_party = os.path.join(self.tmp, "native_views")
    self.app = os.path.join(self.tmp, "app")
    os.makedirs(self.app)

  def make_first_party(self, folder="lottie", **overrides):
    root = os.path.join(self.first_party, folder)
    _write(
        os.path.join(root, nvp.MANIFEST_NAME),
        json.dumps(_manifest(**overrides)),
    )
    _write(os.path.join(root, "android", "LottieView.kt"), "package x\n")
    _write(
        os.path.join(root, "ios", "LottieView.swift"),
        "func registerLottie() {}\n",
    )
    _write(os.path.join(root, "web", "lottie_view.mjs"), "export default {}\n")
    return root

  def make_legacy(self, view, android=True, ios=True, web="web.html"):
    root = os.path.join(self.app, "src", "native_views", view)
    os.makedirs(root, exist_ok=True)
    if android:
      _write(
          os.path.join(root, "android.kt"),
          f"package dev.example.views\n\nfun register{view}Custom() {{}}\n",
      )
    if ios:
      _write(os.path.join(root, "ios.swift"), f"func register{view}() {{}}\n")
    if web:
      _write(os.path.join(root, web), "<div></div>")
    _write(os.path.join(root, "fallback.tsx"), "export default () => null;\n")
    return root


class ResolveTest(_TempDirTest):

  def test_implicit_local_packages_when_native_views_absent(self):
    self.make_legacy("CustomCard", android=False, ios=False)
    self.make_legacy("MapView")
    pkgs = nvp.resolve_app_packages(self.app, {}, self.first_party)
    self.assertEqual(
        [p.name for p in pkgs], ["local/CustomCard", "local/MapView"]
    )
    card, mapv = pkgs
    self.assertTrue(card.implicit)
    self.assertEqual(card.platforms(), ["web"])
    self.assertEqual(card.version, "1.0.0")
    self.assertEqual(mapv.platforms(), ["android", "ios", "web"])
    self.assertEqual(
        mapv.register_symbol("android"),
        "dev.example.views.registerMapViewCustom",
    )
    self.assertEqual(mapv.register_symbol("ios"), "registerMapView")

  def test_first_party_and_path(self):
    self.make_first_party()
    self.make_legacy("CustomCard")
    cfg = {
        "native_views": {
            "@aether/lottie": "^1.0",
            "./src/native_views/CustomCard": {}
        }
    }
    pkgs = nvp.resolve_app_packages(self.app, cfg, self.first_party)
    self.assertEqual(
        [p.name for p in pkgs], ["@aether/lottie", "local/CustomCard"]
    )
    lottie = pkgs[0]
    self.assertEqual(lottie.major, 1)
    self.assertEqual(lottie.source, {"first_party": "^1.0"})
    self.assertEqual(len(lottie.sources("android")), 1)

  def test_only_listed_packages_when_present(self):
    self.make_legacy("CustomCard")
    self.make_legacy("Unused")
    cfg = {"native_views": {"./src/native_views/CustomCard": {}}}
    pkgs = nvp.resolve_app_packages(self.app, cfg, self.first_party)
    self.assertEqual([p.name for p in pkgs], ["local/CustomCard"])

  def test_range_not_satisfied(self):
    self.make_first_party()
    with self.assertRaisesRegex(nvp.PackageError, "wants '\\^2.0'.*1.2.3"):
      nvp.resolve_app_packages(
          self.app,
          {"native_views": {"@aether/lottie": "^2.0"}},
          self.first_party,
      )

  def test_unknown_first_party_and_bare_range_third_party(self):
    with self.assertRaisesRegex(nvp.PackageError, "unknown first-party"):
      nvp.resolve_app_packages(
          self.app, {"native_views": {"@aether/nope": "^1"}}, self.first_party
      )
    with self.assertRaisesRegex(nvp.PackageError, "only @aether/"):
      nvp.resolve_app_packages(
          self.app, {"native_views": {"@acme/x": "^1"}}, self.first_party
      )

  def _package_dir(self, root, name="@acme/charts", version="3.1.0"):
    _write(
        os.path.join(root, nvp.MANIFEST_NAME),
        json.dumps(_manifest(name=name, version=version, component="Charts")),
    )
    _write(os.path.join(root, "android", "ChartsView.kt"), "package x\n")
    _write(
        os.path.join(root, "ios", "ChartsView.swift"),
        "func registerCharts() {}\n",
    )
    _write(os.path.join(root, "web", "lottie_view.mjs"), "export default {}\n")

  def _install_npm(
      self, name="@acme/charts", version="2.4.0", manifest_version=None
  ):
    root = os.path.join(self.app, "node_modules", *name.split("/"))
    self._package_dir(root, name, manifest_version or version)
    _write(
        os.path.join(root, "package.json"),
        json.dumps({
            "name": name,
            "version": version,
            "aether": {"nativeView": nvp.MANIFEST_NAME}
        }),
    )
    return root

  def test_npm_source_reads_the_installed_package(self):
    self._install_npm()
    pkgs = nvp.resolve_app_packages(
        self.app,
        {"native_views": {"@acme/charts": {"npm": "^2.0"}}},
        self.first_party,
    )
    self.assertEqual(
        [(p.name, p.version) for p in pkgs], [("@acme/charts", "2.4.0")]
    )
    self.assertEqual(
        pkgs[0].source, {"npm": "^2.0", "resolved": "node_modules/@acme/charts"}
    )

  def test_npm_source_errors(self):
    cfg = {"native_views": {"@acme/charts": {"npm": "^3.0"}}}
    with self.assertRaisesRegex(nvp.PackageError, "not installed.*npm install"):
      nvp.resolve_app_packages(self.app, cfg, self.first_party)
    self._install_npm()
    with self.assertRaisesRegex(nvp.PackageError, "wants '\\^3.0'.*2.4.0"):
      nvp.resolve_app_packages(self.app, cfg, self.first_party)
    shutil.rmtree(os.path.join(self.app, "node_modules"))
    self._install_npm(manifest_version="2.5.0")
    with self.assertRaisesRegex(nvp.PackageError, "doesn't match"):
      nvp.resolve_app_packages(
          self.app,
          {"native_views": {"@acme/charts": {"npm": "^2"}}},
          self.first_party,
      )

  def test_npm_package_without_aether_manifest_is_rejected(self):
    root = self._install_npm()
    _write(
        os.path.join(root, "package.json"), json.dumps({"name": "@acme/charts"})
    )
    with self.assertRaisesRegex(
        nvp.PackageError, "isn't an Aether native view package"
    ):
      nvp.resolve_app_packages(
          self.app,
          {"native_views": {"@acme/charts": {"npm": "^2"}}},
          self.first_party,
      )

  def _git_repo(self):
    if not shutil.which("git"):
      self.skipTest("git not available")
    repo = os.path.join(self.tmp, "remote")
    self._package_dir(os.path.join(repo, "pkg"))
    env = dict(
        os.environ,
        GIT_AUTHOR_NAME="t",
        GIT_AUTHOR_EMAIL="t@example.com",
        GIT_COMMITTER_NAME="t",
        GIT_COMMITTER_EMAIL="t@example.com",
    )
    for args in (
        ["init", "-q"],
        ["add", "-A"],
        ["commit", "-q", "-m", "v3.1.0"],
        ["tag", "v3.1.0"],
    ):
      subprocess.run(
          ["git", *args], cwd=repo, check=True, env=env, capture_output=True
      )
    return repo

  def test_git_source_fetches_tag_and_records_commit(self):
    repo = self._git_repo()
    cfg = {
        "native_views": {
            "@acme/charts": {
                "git": "file://" + repo,
                "tag": "v3.1.0",
                "subdir": "pkg"
            }
        }
    }
    (pkg,) = nvp.resolve_app_packages(self.app, cfg, self.first_party)
    self.assertEqual((pkg.name, pkg.version), ("@acme/charts", "3.1.0"))
    self.assertEqual(pkg.source["tag"], "v3.1.0")
    self.assertRegex(pkg.source["commit"], "^[0-9a-f]{40}$")
    self.assertTrue(
        pkg.root.startswith(os.path.join(self.app, ".aether", "native_views"))
    )
    # The checkout is reused: resolving again works without the remote.
    shutil.rmtree(repo)
    (again,) = nvp.resolve_app_packages(self.app, cfg, self.first_party)
    self.assertEqual(again.source["commit"], pkg.source["commit"])

  def test_git_source_needs_one_ref(self):
    with self.assertRaisesRegex(
        nvp.PackageError, "exactly one of tag, rev or branch"
    ):
      nvp.resolve_app_packages(
          self.app,
          {"native_views": {"@acme/charts": {"git": "file:///nowhere"}}},
          self.first_party,
      )

  def test_contract_mismatch(self):
    self.make_first_party(contract="^3")
    with self.assertRaisesRegex(
        nvp.PackageError, "contract '\\^3'.*contract 2"
    ):
      nvp.resolve_app_packages(
          self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
      )

  def test_duplicate_component(self):
    self.make_first_party()
    self.make_legacy("Lottie")
    cfg = {
        "native_views": {
            "@aether/lottie": "^1",
            "./src/native_views/Lottie": {}
        }
    }
    with self.assertRaisesRegex(
        nvp.PackageError, "component 'Lottie' is exported by both"
    ):
      nvp.resolve_app_packages(self.app, cfg, self.first_party)

  def test_missing_sources_and_entry(self):
    root = self.make_first_party()
    os.remove(os.path.join(root, "android", "LottieView.kt"))
    with self.assertRaisesRegex(
        nvp.PackageError, "android.sources' matched no files"
    ):
      nvp.load_package(root, {})

  def test_binary_hash_verified(self):
    blob = b"\x7fELF fake"
    good = hashlib.sha256(blob).hexdigest()
    root = self.make_first_party(
        binaries=[{"path": "android/jniLibs/arm64-v8a/libx.so", "sha256": good}]
    )
    _write(
        os.path.join(root, "android", "jniLibs", "arm64-v8a", "libx.so"), blob
    )
    nvp.load_package(root, {})
    _write(
        os.path.join(root, "android", "jniLibs", "arm64-v8a", "libx.so"),
        b"tampered",
    )
    with self.assertRaisesRegex(nvp.PackageError, "has sha256"):
      nvp.load_package(root, {})


class LockfileTest(_TempDirTest):

  def test_lockfile_is_stable_and_tracks_content(self):
    root = self.make_first_party()
    cfg = {"native_views": {"@aether/lottie": "^1"}}
    pkgs = nvp.resolve_app_packages(self.app, cfg, self.first_party)
    path = nvp.write_lockfile(self.app, pkgs)
    with open(path) as f:
      first = json.load(f)
    entry = first["packages"]["@aether/lottie"]
    self.assertEqual(entry["version"], "1.2.3")
    self.assertEqual(entry["platforms"], ["android", "ios", "web"])
    self.assertTrue(entry["integrity"].startswith("sha256-"))

    nvp.write_lockfile(
        self.app, nvp.resolve_app_packages(self.app, cfg, self.first_party)
    )
    with open(path) as f:
      self.assertEqual(json.load(f), first)

    _write(os.path.join(root, "web", "lottie_view.mjs"), "export default 1\n")
    nvp.write_lockfile(
        self.app, nvp.resolve_app_packages(self.app, cfg, self.first_party)
    )
    with open(path) as f:
      self.assertNotEqual(
          json.load(f)["packages"]["@aether/lottie"]["integrity"],
          entry["integrity"],
      )


class ClientVersionsTest(_TempDirTest):

  def resolve(self, cfg):
    return nvp.resolve_app_packages(self.app, cfg, self.first_party)

  def read_client_versions(self):
    with open(os.path.join(self.app, nvp.CLIENT_VERSIONS_NAME)) as f:
      return json.load(f)

  def test_writes_missing_entries_per_platform(self):
    self.make_first_party()
    self.make_legacy("CustomCard", android=False, ios=False)
    cfg = {
        "client_version": "v1",
        "native_views": {
            "@aether/lottie": "^1",
            "./src/native_views/CustomCard": {}
        }
    }
    stamped = nvp.reconcile_client_versions(self.app, cfg, self.resolve(cfg))
    self.assertEqual(stamped, {"android": "v1", "ios": "v1", "web": "v1"})
    data = self.read_client_versions()
    self.assertEqual(
        data["android"],
        {
            "default": "v1",
            "versions": {"v1": {"native_views": {"@aether/lottie": 1}}}
        },
    )
    self.assertEqual(
        data["web"]["versions"]["v1"]["native_views"],
        {"@aether/lottie": 1, "local/CustomCard": 1},
    )

  def test_same_majors_pass_and_minor_bumps_do_not_trip(self):
    root = self.make_first_party()
    cfg = {"native_views": {"@aether/lottie": "^1"}}
    nvp.reconcile_client_versions(self.app, cfg, self.resolve(cfg))
    manifest = _manifest(version="1.9.0")
    _write(os.path.join(root, nvp.MANIFEST_NAME), json.dumps(manifest))
    nvp.reconcile_client_versions(self.app, cfg, self.resolve(cfg))

  def test_mismatch_always_fails_with_message(self):
    root = self.make_first_party()
    self.make_legacy("CustomCard")
    cfg = {
        "client_version": {"android": "v1", "ios": "v1", "web": "v1"},
        "native_views": {
            "@aether/lottie": "^1",
            "./src/native_views/CustomCard": {}
        }
    }
    nvp.reconcile_client_versions(self.app, cfg, self.resolve(cfg))

    _write(
        os.path.join(root, nvp.MANIFEST_NAME),
        json.dumps(_manifest(version="2.0.0")),
    )
    cfg2 = {"client_version": "v1", "native_views": {"@aether/lottie": "^2"}}
    with self.assertRaises(nvp.PackageError) as ctx:
      nvp.reconcile_client_versions(self.app, cfg2, self.resolve(cfg2))
    msg = str(ctx.exception)
    self.assertIn("don't match client_versions.json android/v1", msg)
    self.assertRegex(msg, r"changed  @aether/lottie\s+1 -> 2")
    self.assertIn("removed  local/CustomCard", msg)
    self.assertIn('Set "client_version": "v2"', msg)
    # Nothing was rewritten.
    self.assertEqual(
        self.read_client_versions()["android"]["versions"]["v1"][
            "native_views"
        ],
        {"@aether/lottie": 1, "local/CustomCard": 1},
    )

    cfg3 = dict(cfg2, client_version="v2")
    nvp.reconcile_client_versions(self.app, cfg3, self.resolve(cfg3))
    data = self.read_client_versions()
    self.assertEqual(data["android"]["default"], "v2")
    self.assertEqual(
        data["android"]["versions"]["v2"]["native_views"], {"@aether/lottie": 2}
    )
    self.assertIn("v1", data["android"]["versions"])

  def test_rejects_old_format(self):
    _write(
        os.path.join(self.app, nvp.CLIENT_VERSIONS_NAME),
        json.dumps({
            "android": {
                "versions": {"v2": {"extends": "v1", "native_views": {"*": 1}}}
            }
        }),
    )
    with self.assertRaisesRegex(nvp.PackageError, "no longer supported"):
      nvp.reconcile_client_versions(self.app, {}, [])
    _write(
        os.path.join(self.app, nvp.CLIENT_VERSIONS_NAME),
        json.dumps(
            {"android": {"versions": {"v2": {"native_views": {"*": 1}}}}}
        ),
    )
    with self.assertRaisesRegex(nvp.PackageError, "keys must be package names"):
      nvp.reconcile_client_versions(self.app, {}, [])


class RegistryTest(_TempDirTest):

  def test_registries_call_manifest_register_functions(self):
    self.make_first_party()
    self.make_legacy("CustomCard", ios=False)
    cfg = {
        "native_views": {
            "@aether/lottie": "^1",
            "./src/native_views/CustomCard": {}
        }
    }
    pkgs = nvp.resolve_app_packages(self.app, cfg, self.first_party)
    kt = nvp.kotlin_registry(pkgs)
    self.assertIn("import com.google.aetherux.views.lottie.registerLottie", kt)
    self.assertIn("import dev.example.views.registerCustomCardCustom", kt)
    self.assertIn("    registerLottie() // @aether/lottie@1.2.3", kt)
    self.assertIn("object NativeViewsRegistry {", kt)
    swift = nvp.swift_registry(pkgs)
    self.assertIn("registerLottie() // @aether/lottie@1.2.3", swift)
    self.assertNotIn("CustomCard", swift)
    self.assertIn("No native view packages", nvp.swift_registry([]))

  def test_stamp(self):
    self.make_first_party()
    pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    self.assertEqual(
        nvp.stamp_data(pkgs, "android", "v3"),
        {
            "client_version": "v3",
            "contract": 2,
            "packages": {"@aether/lottie": "1.2.3"},
            # No `security` block: untrusted routes are blocked by default.
            "untrusted_blocked": ["Lottie"]
        },
    )

  def test_stamp_lists_only_packages_blocking_untrusted_routes(self):
    self.make_first_party(security={"untrusted_routes": "allowed"})
    pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    self.assertEqual(nvp.stamp_data(pkgs, "web", "v1")["untrusted_blocked"], [])


class DeclarationsTest(_TempDirTest):

  def test_typescript_declarations_follow_the_manifest(self):
    self.make_first_party(
        props={
            "src": {"type": "string", "doc": "Inline JSON", "required": True},
            "state": {"type": "enum", "values": ["playing", "paused"]},
            "overrides": {"type": "list", "items": "Override"},
            "cache": {"type": "boolean", "platforms": ["android"]}
        },
        types={
            "Override": {
                "keyPath": {
                    "type": "list",
                    "items": "string",
                    "required": True
                }
            }
        },
        events={"onLoadError": {"message": "string"}},
        security={"untrusted_routes": "allowed"},
    )
    pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    dts = nvp.typescript_declarations(pkgs)
    self.assertIn("declare module 'aetherux' {", dts)
    self.assertIn(
        "/** @aether/lottie@1.2.3. (allowed on untrusted routes) */", dts
    )
    self.assertIn(
        "export function Lottie(props: LottieProps): JSX.Element;", dts
    )
    self.assertIn('/** Inline JSON */\n    "src": string;', dts)
    self.assertIn('"state"?: "playing" | "paused";', dts)
    self.assertIn('"overrides"?: Array<LottieOverride>;', dts)
    self.assertIn("export interface LottieOverride {", dts)
    self.assertIn('"keyPath": Array<string>;', dts)
    self.assertIn("(android only)", dts)
    self.assertIn('"onLoadError"?: (event: {"message": string}) => void;', dts)
    self.assertIn("declare module 'aether' {", dts)
    self.assertIn(
        "export {LottieOverride, LottieProps, Lottie} from 'aetherux';", dts
    )
    self.assertIn(
        "declare global {\n  namespace JSX {\n    interface"
        " IntrinsicElements {",
        dts,
    )
    self.assertIn("Lottie: import('aetherux').LottieProps;", dts)
    path = nvp.write_declarations(self.app, pkgs)
    self.assertEqual(os.path.basename(path), "aether_native_views.d.ts")

  def test_app_typescript_declarations_combines_standard_ambient_and_native_views(
      self,
  ):
    self.make_first_party(
        props={"src": {"type": "string", "required": True}},
    )
    pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    app_dts = nvp.app_typescript_declarations(pkgs)
    # Standard Aether primitives surface (including form control props)
    self.assertIn("export interface BoxProps", app_dts)
    self.assertIn("export interface SliderProps extends BoxProps", app_dts)
    self.assertIn("export interface PickerProps extends BoxProps", app_dts)
    self.assertIn("declare module 'aether' {", app_dts)
    # Ambient Globals & Hooks surface
    self.assertIn("export const Aether: AetherGlobal;", app_dts)
    self.assertIn("export function useState<T>(", app_dts)
    # Compact LLM-optimized size (< 15 KB even with native views)
    self.assertLess(len(app_dts), 15000)
    # App Native Views surface
    self.assertIn("export interface LottieProps {", app_dts)
    self.assertIn('"src": string;', app_dts)
    self.assertIn("export {LottieProps, Lottie} from 'aetherux';", app_dts)
    self.assertIn("Lottie: import('aetherux').LottieProps;", app_dts)

  def test_kotlin_declarations_follow_the_manifest(self):
    self.make_first_party(
        props={
            "src": {"type": "string", "doc": "Inline JSON"},
            "progress": {"type": "number"},
            "state": {"type": "enum", "values": ["playing", "paused"]},
            "overrides": {"type": "list", "items": "Override"},
            "cache": {"type": "boolean", "platforms": ["android"]}
        },
        types={"Override": {"keyPath": {"type": "list", "items": "string"}}},
        events={"onLoadError": {"message": "string"}},
    )
    pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    kt = nvp.kotlin_declarations(pkgs)
    self.assertIn("package com.google.aetherux.dsl", kt)
    self.assertIn("data class LottieOverride(", kt)
    self.assertIn("val keyPath: List<String>? = null,", kt)
    self.assertIn('@AetherNativeView("Lottie")', kt)
    self.assertIn("fun Lottie(", kt)
    self.assertIn("/** Inline JSON */\n  src: String? = null,", kt)
    self.assertIn("progress: Number? = null,", kt)
    self.assertIn("state: String? = null,", kt)
    self.assertIn("overrides: List<LottieOverride>? = null,", kt)
    self.assertIn("onLoadError: (() -> Unit)? = null,", kt)
    kt_path = nvp.write_kotlin_declarations(self.app, pkgs)
    self.assertEqual(os.path.basename(kt_path), "aether_native_views.kt")


class StageWebCliTest(_TempDirTest):

  def _app(self):
    self.make_first_party()
    cfg = {"native_views": {"@aether/lottie": "^1"}}
    _write(os.path.join(self.app, "aether_app_config.json"), json.dumps(cfg))
    return cfg

  def test_stage_web_checks_client_versions_without_writing(self):
    self._app()
    dist = os.path.join(self.tmp, "dist")
    argv = [
        "stage-web",
        "--app",
        self.app,
        "--dist",
        dist,
        "--first-party",
        self.first_party
    ]
    self.assertEqual(nvp.main(argv), 1)
    self.assertFalse(
        os.path.exists(os.path.join(self.app, nvp.CLIENT_VERSIONS_NAME))
    )
    self.assertFalse(os.path.exists(os.path.join(self.app, nvp.LOCKFILE_NAME)))

    pkgs = nvp.resolve_app_packages(self.app, self._app(), self.first_party)
    nvp.reconcile_client_versions(self.app, {}, pkgs)
    self.assertEqual(nvp.main(argv), 0)
    staged = os.path.join(dist, "native_views", "Lottie")
    self.assertTrue(os.path.isfile(os.path.join(staged, "web.js")))
    with open(os.path.join(dist, "native_views", "native_views.json")) as f:
      self.assertEqual(json.load(f)["packages"], {"@aether/lottie": "1.2.3"})
    catalog_path = os.path.join(dist, "a2ui", "catalog.json")
    self.assertTrue(os.path.isfile(catalog_path))
    with open(catalog_path) as f:
      catalog = json.load(f)
    self.assertEqual(catalog["catalogId"], "/dist/a2ui/catalog.json")
    self.assertEqual(
        catalog["extends"],
        "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json",
    )
    self.assertIn("Lottie", catalog["components"])
    self.assertEqual(catalog["x-aether-generator"], nvp.A2UI_CATALOG_GENERATOR)
    app_dts_path = os.path.join(dist, nvp.APP_DECLARATIONS_NAME)
    self.assertTrue(os.path.isfile(app_dts_path))
    with open(app_dts_path) as f:
      app_dts = f.read()
    self.assertIn("export interface BoxProps", app_dts)
    self.assertIn("export const Aether: AetherGlobal;", app_dts)
    self.assertIn("export interface LottieProps {", app_dts)
    self.assertFalse(os.path.exists(os.path.join(self.app, nvp.LOCKFILE_NAME)))

  def test_stage_web_without_packages_removes_only_its_own_catalog(self):
    dist = os.path.join(self.tmp, "dist")
    catalog_path = os.path.join(dist, "a2ui", "catalog.json")
    nvp.write_a2ui_catalog(dist, [])
    self.assertTrue(os.path.isfile(catalog_path))
    nvp.stage_web([], os.path.join(dist, "native_views"), [], "1")
    self.assertFalse(os.path.exists(catalog_path))
    # Even with no native view packages, dist/aether_app.d.ts is still written
    # with the standard + ambient Aether TypeScript surface.
    app_dts_path = os.path.join(dist, nvp.APP_DECLARATIONS_NAME)
    self.assertTrue(os.path.isfile(app_dts_path))
    with open(app_dts_path) as f:
      app_dts = f.read()
    self.assertIn("export interface BoxProps", app_dts)
    self.assertIn("export const Aether: AetherGlobal;", app_dts)

    # A catalog written by the compiler fallback is left alone.
    _write(
        catalog_path, json.dumps({"x-aether-generator": "aether_a2ui_compiler"})
    )
    nvp.stage_web([], os.path.join(dist, "native_views"), [], "1")
    self.assertTrue(os.path.isfile(catalog_path))


class VendorAndScaffoldTest(_TempDirTest):

  def test_vendor_candidates_env_and_missing(self):
    root = self.make_first_party(
        web={
            "entry": "web/lottie_view.mjs",
            "vendor": {
                "web/vendor/player.js": [
                    "node_modules/p/player.js"
                ],
                "bundle.js": ["${NVP_TEST_BUNDLE}", "node_modules/b/bundle.js"],
                "missing.js": ["nowhere/missing.js"]
            }
        }
    )
    ws = os.path.join(self.tmp, "ws")
    _write(os.path.join(ws, "node_modules", "p", "player.js"), "p")
    bundle = os.path.join(self.tmp, "out", "bundle.js")
    _write(bundle, "b")
    pkg = nvp.load_package(root, {})
    os.environ["NVP_TEST_BUNDLE"] = bundle
    self.addCleanup(os.environ.pop, "NVP_TEST_BUNDLE", None)
    found, missing = pkg.web_vendor([ws])
    self.assertEqual(
        found,
        [
            (bundle, "bundle.js"),
            (
                os.path.join(ws, "node_modules", "p", "player.js"),
                "web/vendor/player.js",
            )
        ],
    )
    self.assertEqual(missing, ["missing.js"])
    os.environ["NVP_TEST_BUNDLE"] = ""
    found, _ = pkg.web_vendor([ws])
    self.assertNotIn("bundle.js", [rel for _, rel in found])

  def test_vendor_must_be_a_map_of_lists(self):
    errors = nvp.validate_manifest(
        _manifest(web={"entry": "w.mjs", "vendor": {"a": "b"}})
    )
    self.assertTrue(any("web.vendor" in e for e in errors), errors)

  def test_gradle_and_swift_package_dependencies(self):
    self.make_first_party(
        android={
            "sources": ["android/*.kt"],
            "register": "x.registerLottie",
            "maven": ["com.airbnb.android:lottie-compose:6.4.1"]
        },
        ios={
            "sources": ["ios/*.swift"],
            "register": "registerLottie",
            "spm": [{
                "url": "https://github.com/airbnb/lottie-spm",
                "from": "4.6.0",
                "product": "Lottie"
            }]
        },
    )
    pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    gradle = nvp.gradle_dependencies(pkgs)
    self.assertIn(
        'add("implementation", "com.airbnb.android:lottie-compose:6.4.1")',
        gradle,
    )
    swift = nvp.swift_package_manifest(pkgs)
    self.assertTrue(swift.startswith("// swift-tools-version:"))
    self.assertIn(
        '.package(url: "https://github.com/airbnb/lottie-spm", from: "4.6.0")',
        swift,
    )
    self.assertIn('.product(name: "Lottie", package: "lottie-spm")', swift)
    empty = nvp.swift_package_manifest([])
    self.assertIn("dependencies: [\n\n    ]", empty)
    self.assertEqual(nvp.gradle_dependencies([]).count("add("), 0)

    # Local path / environment variable SPM dependency (e.g. THREE_LIVE_IOS_DIR).
    self.make_first_party(
        folder="three-live",
        name="@aether/three-live",
        component="ThreeLive",
        ios={
            "sources": ["ios/*.swift"],
            "register": "registerThreeLive",
            "spm": [
                {"path": "${THREE_LIVE_IOS_DIR}", "product": "ThreeLiveView"}
            ]
        },
    )
    tl_pkgs = nvp.resolve_app_packages(
        self.app,
        {"native_views": {"@aether/three-live": "^1"}},
        self.first_party,
    )
    os.environ.pop("THREE_LIVE_IOS_DIR", None)
    self.assertIn(
        "dependencies: [\n\n    ]", nvp.swift_package_manifest(tl_pkgs)
    )
    os.environ["THREE_LIVE_IOS_DIR"] = "/opt/ThreeLiveView"
    try:
      tl_swift = nvp.swift_package_manifest(tl_pkgs)
      self.assertIn('.package(path: "/opt/ThreeLiveView")', tl_swift)
      self.assertIn(
          '.product(name: "ThreeLiveView", package: "ThreeLiveView")', tl_swift
      )
    finally:
      os.environ.pop("THREE_LIVE_IOS_DIR", None)

  def test_flutter_manifest_implicit_package_and_client_versions(self):
    errors = nvp.validate_manifest(
        _manifest(
            flutter={
                "sources": ["flutter/*.dart"],
                "register": "registerLottie",
                "pubspec_deps": {
                    "lottie": "^3.1.0",
                    "local_helper": {"path": "../helper"}
                }
            }
        )
    )
    self.assertEqual(errors, [])

    bad_errors = nvp.validate_manifest(
        _manifest(
            flutter={
                "sources": ["flutter/*.dart"],
                "register": "registerLottie",
                "pubspec_deps": {"bad": 42}
            }
        )
    )
    self.assertTrue(
        any("flutter.pubspec_deps" in e for e in bad_errors), bad_errors
    )

    # Implicit local package with only flutter.dart + fallback.tsx.
    local_dir = os.path.join(self.app, "src", "native_views", "Sparkline")
    _write(
        os.path.join(local_dir, "flutter.dart"),
        "import 'package:aether_flutter/aether_flutter.dart';\n"
        "void registerSparkline(NativeViewRegistry r) {}\n",
    )
    _write(os.path.join(local_dir, "fallback.tsx"), "export default null;\n")
    pkgs = nvp.resolve_app_packages(self.app, {}, self.first_party)
    self.assertEqual(len(pkgs), 1)
    self.assertTrue(pkgs[0].implements("flutter"))
    self.assertFalse(pkgs[0].implements("android"))
    self.assertEqual(pkgs[0].register_symbol("flutter"), "registerSparkline")
    self.assertEqual(
        pkgs[0].manifest["flutter"]["register"], "registerSparkline"
    )

    # configured_platforms + reconcile_client_versions for Flutter-only apps.
    flutter_cfg = {
        "platforms": ["flutter", "web"],
        "client_version": {"flutter": "1.2.0", "web": "web"}
    }
    self.assertEqual(nvp.configured_platforms(flutter_cfg), ("flutter", "web"))
    self.assertEqual(nvp.configured_platforms({}), nvp.PLATFORMS)
    stamped = nvp.reconcile_client_versions(self.app, flutter_cfg, pkgs)
    self.assertEqual(stamped, {"flutter": "1.2.0", "web": "web"})
    book = nvp.load_client_versions(self.app)
    self.assertEqual(set(book.keys()), {"flutter", "web"})
    self.assertEqual(
        book["flutter"]["versions"]["1.2.0"]["native_views"],
        {"local/Sparkline": 1},
    )
    self.assertEqual(book["web"]["versions"]["web"]["native_views"], {})

    # macOS falls back to ios implementation when macos block is omitted.
    self.make_first_party()
    lottie_pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    self.assertTrue(lottie_pkgs[0].implements("macos"))
    self.assertEqual(
        lottie_pkgs[0].register_symbol("macos"),
        lottie_pkgs[0].register_symbol("ios"),
    )
    self.assertIn(
        "registerLottie()",
        nvp.swift_registry(lottie_pkgs, platform="macos"),
    )


class FirstPartyPackagesTest(unittest.TestCase):
  """Every in-tree first-party package must load cleanly."""

  def test_all_first_party_manifests_load(self):
    root = os.path.join(_PROJECT_ROOT, "native_views")
    for folder in sorted(os.listdir(root)):
      path = os.path.join(root, folder)
      if os.path.isfile(os.path.join(path, nvp.MANIFEST_NAME)):
        with self.subTest(folder=folder):
          pkg = nvp.load_package(path, {"first_party": "*"})
          self.assertEqual(pkg.name, nvp.FIRST_PARTY_SCOPE + folder)


if __name__ == "__main__":
  unittest.main()
