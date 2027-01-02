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

import dataclasses
import hashlib
import importlib.util
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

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
      "contract": "^3",
      "component": "Lottie",
      "android": {
          "sources": ["android/*.kt"],
          "register": "com.google.aetherux.views.lottie.registerLottie",
      },
      "ios": {"sources": ["ios/*.swift"], "register": "registerLottie"},
      "web": {"entry": "web/lottie_view.mjs"},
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
            "p": {"type": "string", "platforms": ["tv"]},
        },
        "binaries": [{"path": "a.so", "sha256": "XYZ"}],
        "security": {"untrusted_routes": "maybe"},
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
        "untrusted_routes",
    ]:
      self.assertIn(needle, joined)

  def test_enum_default_and_typed_lists(self):
    m = _manifest(
        props={
            "state": {"type": "enum", "values": ["a", "b"], "default": "c"},
            "overrides": {"type": "list", "items": "Override"},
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
            "./src/native_views/CustomCard": {},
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
            "aether": {"nativeView": nvp.MANIFEST_NAME},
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
                "subdir": "pkg",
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
    self.make_first_party(contract="^2")
    with self.assertRaisesRegex(
        nvp.PackageError, r"contract '\^2'.*contract 4 \(supports 3\.\.4\)"
    ):
      nvp.resolve_app_packages(
          self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
      )

  def test_web_plugins_a_package_needs(self):
    self.make_first_party(
        folder="game",
        name="@aether/game",
        component="GameView",
        web={"entry": "web/lottie_view.mjs", "plugins": ["actions"]},
    )
    self.make_first_party(
        folder="maps",
        name="@aether/maps",
        component="MapView",
        web={"entry": "web/lottie_view.mjs", "plugins": ["canvas2d", "actions"]},
    )
    config = {"native_views": {"@aether/game": "^1", "@aether/maps": "^1"}}
    packages = nvp.resolve_app_packages(self.app, config, self.first_party)
    needs = {
        "actions": ["@aether/game", "@aether/maps"],
        "canvas2d": ["@aether/maps"],
    }
    self.assertEqual(nvp.stamp_data(packages, "web", "v1")["web_plugins"], needs)
    self.assertNotIn("web_plugins", nvp.stamp_data(packages, "android", "v1"))

    _write(os.path.join(self.app, "aether_app_config.json"), json.dumps(config))
    out = os.path.join(self.app, "plugins.json")
    args = ["web-plugins", "--app", self.app, "--out", out]
    self.assertEqual(nvp.main(args + ["--first-party", self.first_party]), 0)
    with open(out, encoding="utf-8") as f:
      self.assertEqual(json.load(f), {"web_plugins": needs})

    self.make_first_party(web={"entry": "web/lottie_view.mjs", "plugins": "actions"})
    with self.assertRaisesRegex(nvp.PackageError, "must be a list of plugin names"):
      nvp.resolve_app_packages(
          self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
      )

  def test_contract_4_children_manifest_validation_and_web_template(self):
    # Contract 4 container native view (`children: true` + `contract: "^4"`).
    root = self.make_first_party(
        folder="card-shell",
        name="@aether/card-shell",
        component="CardShell",
        contract="^4",
        children=True,
        web={"entry": "web/web.html"},
    )
    _write(
        os.path.join(root, "web", "web.html"),
        "<ae-card-shell>${children||}${fallback||}</ae-card-shell>",
    )
    (pkg,) = nvp.resolve_app_packages(
        self.app,
        {"native_views": {"@aether/card-shell": "^1"}},
        self.first_party,
    )
    self.assertTrue(pkg.manifest.get("children"))
    dts = nvp.typescript_declarations([pkg])
    self.assertIn("    children?: unknown;", dts)
    self.assertNotIn("    children?: never;", dts)
    lock = nvp.lock_data([pkg], self.app)
    self.assertTrue(lock["packages"]["@aether/card-shell"].get("children"))
    stamp = nvp.stamp_data([pkg], "web", "v1")
    self.assertEqual(stamp.get("children_components"), ["CardShell"])
    a2ui_cat = nvp.a2ui_catalog_data([pkg])
    self.assertTrue(a2ui_cat["components"]["CardShell"].get("children"))

    # `children: true` requires Contract 4 (cannot claim `^3`).
    self.make_first_party(
        folder="bad-c3-children",
        name="@aether/bad-c3-children",
        component="BadC3Children",
        contract="^3",
        children=True,
    )
    with self.assertRaisesRegex(nvp.PackageError, "requires native view contract 4"):
      nvp.resolve_app_packages(
          self.app,
          {"native_views": {"@aether/bad-c3-children": "^1"}},
          self.first_party,
      )

    # `children` is a reserved prop name with Contract 4 §6.6 diagnostic.
    self.make_first_party(
        folder="bad-prop",
        name="@aether/bad-prop",
        component="BadProp",
        contract="^4",
        props={"children": {"type": "string"}},
    )
    with self.assertRaisesRegex(nvp.PackageError, "props\\.children is reserved.*contract 4"):
      nvp.resolve_app_packages(
          self.app,
          {"native_views": {"@aether/bad-prop": "^1"}},
          self.first_party,
      )

  def test_fallback_is_a_reserved_prop_name(self):
    self.make_first_party(props={"fallback": {"type": "string"}})
    with self.assertRaisesRegex(nvp.PackageError, "fallback"):
      nvp.resolve_app_packages(
          self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
      )

  def test_web_template_children_placeholder_is_rejected(self):
    root = self.make_legacy("CustomCard", android=False, ios=False)
    _write(os.path.join(root, "web.html"), "<x-card>${children||}</x-card>")
    with self.assertRaisesRegex(
        nvp.PackageError, "take no children.*\\$\\{fallback\\|\\|\\}"
    ):
      nvp.resolve_app_packages(self.app, {}, self.first_party)
    _write(os.path.join(root, "web.html"), "<x-card>${fallback||}</x-card>")
    pkgs = nvp.resolve_app_packages(self.app, {}, self.first_party)
    self.assertEqual([p.name for p in pkgs], ["local/CustomCard"])

  def test_duplicate_component(self):
    self.make_first_party()
    self.make_legacy("Lottie")
    cfg = {
        "native_views": {
            "@aether/lottie": "^1",
            "./src/native_views/Lottie": {},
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
            "./src/native_views/CustomCard": {},
        },
    }
    stamped = nvp.reconcile_client_versions(self.app, cfg, self.resolve(cfg))
    self.assertEqual(stamped, {"android": "v1", "ios": "v1", "web": "v1"})
    data = self.read_client_versions()
    self.assertEqual(
        data["android"],
        {
            "default": "v1",
            "versions": {"v1": {"native_views": {"@aether/lottie": 1}}},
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
            "./src/native_views/CustomCard": {},
        },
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
            "./src/native_views/CustomCard": {},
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
            "contract": 4,
            "packages": {"@aether/lottie": "1.2.3"},
            # No `security` block: untrusted routes are blocked by default.
            "untrusted_blocked": ["Lottie"],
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
            "cache": {"type": "boolean", "platforms": ["android"]},
        },
        types={
            "Override": {
                "keyPath": {
                    "type": "list",
                    "items": "string",
                    "required": True,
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
    self.assertNotIn("declare module 'aetherux'", dts)
    self.assertNotIn("declare module 'aether'", dts)
    self.assertIn('declare module "@aether/lottie" {', dts)
    self.assertIn(
        "/** @aether/lottie@1.2.3. (allowed on untrusted routes) */", dts
    )
    self.assertIn(
        "export function Lottie(props: LottieProps): JSX.Element;", dts
    )
    self.assertIn("export default Lottie;", dts)
    self.assertIn('/** Inline JSON */\n    "src": string;', dts)
    self.assertIn('"state"?: "playing" | "paused";', dts)
    self.assertIn('"overrides"?: Array<LottieOverride>;', dts)
    self.assertIn("export interface LottieOverride {", dts)
    self.assertIn('"keyPath": Array<string>;', dts)
    self.assertIn("(android only)", dts)
    self.assertIn('"onLoadError"?: (event: {"message": string}) => void;', dts)
    # Native views take no children (contract 3): `fallback` is the only one.
    self.assertIn("    fallback?: unknown;", dts)
    self.assertIn("    children?: never;", dts)
    path = nvp.write_declarations(self.app, pkgs)
    self.assertEqual(os.path.basename(path), "aether_native_views.d.ts")

    # Local `src/native_views/<View>/` packages generate `<View>/index.d.ts` on
    # disk so relative imports (`../native_views/CustomCard`) resolve cleanly.
    self.make_legacy("CustomCard", ios=False)
    local_pkgs = nvp.resolve_app_packages(
        self.app,
        {"native_views": {"./src/native_views/CustomCard": {}}},
        self.first_party,
    )
    nvp.write_declarations(self.app, local_pkgs)
    local_dts_path = os.path.join(
        self.app, "src", "native_views", "CustomCard", "index.d.ts"
    )
    self.assertTrue(os.path.isfile(local_dts_path))
    with open(local_dts_path, "r", encoding="utf-8") as f:
      local_dts = f.read()
    self.assertIn("export interface CustomCardProps {", local_dts)
    self.assertIn(
        "export function CustomCard(props: CustomCardProps): JSX.Element;",
        local_dts,
    )
    self.assertIn("export default CustomCard;", local_dts)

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
    # App Native Views surface (scoped to `@aether/lottie`, never `aetherux`)
    self.assertIn('declare module "@aether/lottie" {', app_dts)
    self.assertIn("export interface LottieProps {", app_dts)
    self.assertIn('"src": string;', app_dts)
    self.assertNotIn("from 'aetherux'", app_dts)

  def test_kotlin_declarations_follow_the_manifest(self):
    self.make_first_party(
        props={
            "src": {"type": "string", "doc": "Inline JSON"},
            "progress": {"type": "number"},
            "state": {"type": "enum", "values": ["playing", "paused"]},
            "overrides": {"type": "list", "items": "Override"},
            "cache": {"type": "boolean", "platforms": ["android"]},
        },
        types={"Override": {"keyPath": {"type": "list", "items": "string"}}},
        events={"onLoadError": {"message": "string"}},
    )
    pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    kt = nvp.kotlin_declarations(pkgs)
    self.assertIn("package com.google.aetherux", kt)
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


class PackageModuleTest(_TempDirTest):
  """`module` and `module_types` (README §8.5)."""

  def setUp(self):
    super().setUp()
    self.root = os.path.join(self.app, "gauge")
    self.manifest = _manifest(
        name="@acme/gauge",
        component="Gauge",
        module="src/gauge.tsx",
        module_types="src/gauge.d.ts",
    )
    for block in ("android", "ios"):
      del self.manifest[block]
    _write(os.path.join(self.root, "web", "lottie_view.mjs"), "export {};\n")
    _write(
        os.path.join(self.root, "src", "gauge.tsx"),
        "export function useGauge() { return useState(0); }\n",
    )
    _write(
        os.path.join(self.root, "src", "gauge.d.ts"),
        "// Copyright Acme.\n//\n// A license.\n\n"
        "export interface GaugeState {\n  value: number;\n}\n"
        "export declare function useGauge(): GaugeState;\n",
    )

  def resolve(self):
    _write(
        os.path.join(self.root, nvp.MANIFEST_NAME), json.dumps(self.manifest)
    )
    return nvp.resolve_app_packages(
        self.app, {"native_views": {"./gauge": {}}}, self.first_party
    )

  def test_lockfile_says_where_the_module_is(self):
    path = nvp.write_lockfile(self.app, self.resolve())
    with open(path, encoding="utf-8") as f:
      entry = json.load(f)["packages"]["@acme/gauge"]
    self.assertEqual(entry["module"], "gauge/src/gauge.tsx")

  def test_first_party_modules_are_not_in_the_lockfile(self):
    root = self.make_first_party(module="kit.ts", module_types="kit.d.ts")
    _write(os.path.join(root, "kit.ts"), "export const a = 1;\n")
    _write(os.path.join(root, "kit.d.ts"), "export const a: number;\n")
    packages = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    entry = nvp.lock_data(packages, self.app)["packages"]["@aether/lottie"]
    self.assertNotIn("module", entry)

  def test_declarations_include_the_modules_types(self):
    text = nvp.typescript_declarations(self.resolve())
    module = text[text.index('declare module "@acme/gauge" {') :]
    self.assertIn("  export function Gauge(props: GaugeProps)", module)
    self.assertIn("  export interface GaugeState {\n    value: number;", module)
    self.assertIn("  export function useGauge(): GaugeState;\n}", module)
    self.assertNotIn("license", module)

  def test_invalid_modules_are_rejected(self):
    for overrides, expected in (
        ({"module": "../gauge.tsx"}, "'module' must be a .ts or .tsx file"),
        ({"module": "/gauge.tsx"}, "'module' must be a .ts or .tsx file"),
        ({"module": "src/gauge.js"}, "'module' must be a .ts or .tsx file"),
        ({"module": "src/gauge.d.ts"}, "'module' must be a .ts or .tsx file"),
        ({"module_types": "src/gauge.ts"}, "'module_types' must be a .d.ts"),
        ({"module_types": None}, "'module_types' must be a .d.ts"),
        ({"module": "src/gone.tsx"}, "module not found"),
    ):
      with self.subTest(overrides=overrides):
        original = dict(self.manifest)
        self.manifest.update(overrides)
        with self.assertRaisesRegex(nvp.PackageError, expected):
          self.resolve()
        self.manifest = original
    del self.manifest["module_types"]
    with self.assertRaisesRegex(nvp.PackageError, "go together"):
      self.resolve()

  def test_a_first_party_module_is_at_the_top(self):
    errors = nvp.validate_manifest(
        _manifest(module="src/kit.ts", module_types="src/kit.d.ts")
    )
    self.assertTrue(any("top of the package" in e for e in errors), errors)

  def test_a_module_linked_from_outside_the_package_is_rejected(self):
    outside = os.path.join(self.tmp, "outside.tsx")
    _write(outside, "export const secret = 1;\n")
    path = os.path.join(self.root, "src", "gauge.tsx")
    os.remove(path)
    os.symlink(outside, path)
    with self.assertRaises(nvp.PackageError):
      self.resolve()


class GymTest(_TempDirTest):
  """`gym` (README §8.7)."""

  def setUp(self):
    super().setUp()
    self.root = self.make_first_party(
        gym={"command": [sys.executable, "tools/gym.py"]}
    )
    _write(os.path.join(self.root, "tools", "gym.py"), "")
    self.calls = []

  def run_gym(self, *args):
    def run(command, env, check):
      del env, check
      self.calls.append(command)
      return mock.Mock(returncode=7)

    with mock.patch.object(
        nvp, "default_first_party_root", return_value=os.path.dirname(self.root)
    ):
      return nvp.run_gym(list(args), run=run)

  def test_passes_arguments_app_and_exit_code(self):
    _write(
        os.path.join(self.app, "aether_app_config.json"),
        json.dumps({"native_views": {nvp.load_package(self.root, {}).name: "*"}}),
    )
    self.assertEqual(self.run_gym("check", "--app", self.app, "--level", "a"), 7)
    program = os.path.join(self.root, "tools", "gym.py")
    expected = [sys.executable, program, "check", "--level", "a", "--app", self.app]
    self.assertEqual(self.calls, [expected])

  def test_an_app_without_a_gym_or_config_is_an_error(self):
    self.assertEqual(self.run_gym("check", "--app", self.app), 1)
    _write(os.path.join(self.app, "aether_app_config.json"), '{"native_views": {}}')
    self.assertEqual(self.run_gym("check", "--app", self.app), 1)
    self.assertEqual(self.calls, [])

  def test_the_block_is_checked(self):
    for gym in ({}, {"command": []}, {"command": "x"}, {"command": ["x"], "y": 1}):
      errors = nvp.validate_manifest(
          {"name": "@a/b", "version": "1.0.0", "contract": "^3", "component": "B", "gym": gym}
      )
      self.assertTrue(any("'gym' must be" in e for e in errors), gym)


class AssetCompilersTest(_TempDirTest):
  """`asset_compilers` (README §8.6)."""

  def setUp(self):
    super().setUp()
    self.root = self.make_first_party(
        asset_compilers=[{
            "match": ["src/game/**/*.ts"],
            "command": ["/bin/sh", "build/compile.sh"],
            "inputs": ["build/**"],
            "exclude": {"web": ["**/*.usdz"], "ios": ["**/*.glb"]},
        }]
    )
    # Writes one file per platform, and a copy of each source in upper case.
    self.write_command(
        'find "$app/src/game" -type f | while IFS= read -r f; do\n'
        '  name="${f##*/}"\n'
        '  put "rules/$name.js" "$(tr \'[:lower:]\' \'[:upper:]\' < "$f")"\n'
        "done\n"
        "put ship.glb glb\n"
        "put models/ship.usdz usdz\n"
    )
    _write(os.path.join(self.app, "src", "game", "game.ts"), "rules")
    self.runs = 0
    self.logs = []

  def write_command(self, body):
    _write(
        os.path.join(self.root, "build", "compile.sh"),
        "#!/bin/sh\n"
        "set -eu\n"
        '[ "$#" -eq 4 ] && [ "$1" = "--app" ] && [ "$3" = "--out" ]\n'
        'app="$2"\n'
        'out="$4"\n'
        '[ -z "$(ls -A "$out")" ]\n'
        "put() {\n"
        '  case "$1" in */*) mkdir -p "$out/${1%/*}" ;; esac\n'
        "  printf '%s' \"$2\" > \"$out/$1\"\n"
        "}\n"
        + body,
    )

  def run_compilers(self, config=None, packages=None, **kwargs):
    def run(*args, **run_kwargs):
      self.runs += 1
      self.assertEqual(run_kwargs["cwd"], packages[0].root)
      return subprocess.run(*args, **run_kwargs, **kwargs)

    packages = packages or nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    return nvp.run_asset_compilers(
        packages, config or {}, self.app, run=run, log=self.logs.append
    )

  def cache(self):
    path = os.path.join(self.app, ".aether", "assets", "aether_lottie")
    return sorted(os.listdir(path)) if os.path.isdir(path) else []

  def staged(self, packages, platform):
    dest = os.path.join(self.tmp, platform)
    if platform == "web":
      nvp.stage_web(
          packages, os.path.join(dest, "native_views"), [], client_version="v1"
      )
      root = os.path.join(dest, "native_views", "Lottie", "app")
    else:
      nvp.stage_app_assets(packages, platform, dest)
      root = os.path.join(dest, "aether_native_views", "Lottie")
    return sorted(
        os.path.relpath(os.path.join(d, f), root)
        for d, _, files in os.walk(root)
        for f in files
    )

  def test_output_is_staged_without_what_a_platform_excludes(self):
    packages = self.run_compilers()
    self.assertEqual(
        self.staged(packages, "web"), ["rules/game.ts.js", "ship.glb"]
    )
    self.assertEqual(
        self.staged(packages, "android"),
        ["models/ship.usdz", "rules/game.ts.js", "ship.glb"],
    )
    for platform in ("ios", "macos"):
      self.assertEqual(
          self.staged(packages, platform),
          ["models/ship.usdz", "rules/game.ts.js"],
      )
    with open(
        os.path.join(
            self.tmp, "ios/aether_native_views/Lottie/rules/game.ts.js"
        ),
        encoding="utf-8",
    ) as f:
      self.assertEqual(f.read(), "RULES")

  def test_stale_files_are_removed(self):
    _write(os.path.join(self.app, "src", "game", "old.ts"), "old")
    packages = self.run_compilers()
    for platform in ("web", "android"):
      self.assertIn("rules/old.ts.js", self.staged(packages, platform))
    os.remove(os.path.join(self.app, "src", "game", "old.ts"))
    packages = self.run_compilers()
    for platform in ("web", "android"):
      self.assertNotIn("rules/old.ts.js", self.staged(packages, platform))
    shutil.rmtree(os.path.join(self.app, "src", "game"))
    packages = self.run_compilers()
    for platform in ("web", "android", "ios"):
      self.assertEqual(self.staged(packages, platform), [])

  def test_no_match_runs_nothing(self):
    shutil.rmtree(os.path.join(self.app, "src", "game"))
    _write(os.path.join(self.app, "src/game/node_modules/a/b.ts"), "x")
    packages = self.run_compilers()
    self.assertEqual((self.runs, self.logs, self.cache()), (0, [], []))
    self.assertEqual(packages[0].app_assets, ())

  def test_compiled_sources_are_listed(self):
    packages = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    _write(os.path.join(self.app, "src", "other.ts"), "x")
    self.assertEqual(
        nvp.asset_compiler_sources(packages, self.app),
        {os.path.join(self.app, "src", "game", "game.ts")},
    )

  def test_unchanged_inputs_reuse_the_output(self):
    self.run_compilers()
    self.run_compilers()
    self.assertEqual(self.runs, 1)
    self.assertEqual(len(self.logs), 2)
    self.assertIn("compiling app assets (1 file)", self.logs[0])
    self.assertIn("up to date", self.logs[1])

  def test_every_input_is_part_of_the_hash(self):
    self.run_compilers()
    game = os.path.join(self.app, "src", "game", "game.ts")
    compiler = os.path.join(self.tmp, "aether_compiler_cli")
    _write(compiler, "#!/bin/sh\n")
    os.chmod(compiler, 0o755)
    manifest = os.path.join(self.root, nvp.MANIFEST_NAME)

    def edit_manifest(**changes):
      with open(manifest, encoding="utf-8") as f:
        data = json.load(f)
      data["asset_compilers"][0].update(changes.pop("compiler", {}))
      _write(manifest, json.dumps({**data, **changes}))

    changes = {
        "an app file": lambda: _write(game, "other rules"),
        "a new app file": lambda: _write(game.replace("game.ts", "b.ts"), "b"),
        "a renamed app file": lambda: os.rename(
            game, game.replace("game.ts", "main.ts")
        ),
        "a package input": lambda: _write(
            os.path.join(self.root, "build", "data.json"), "{}"
        ),
        "the version": lambda: edit_manifest(version="1.2.4"),
        "the command": lambda: edit_manifest(
            compiler={"command": ["/bin/sh", "-u", "build/compile.sh"]}
        ),
        "the compiler": lambda: os.environ.update(AETHER_COMPILER=compiler),
    }
    with mock.patch.dict(os.environ):
      for i, (name, change) in enumerate(changes.items()):
        with self.subTest(name):
          change()
          self.run_compilers()
          self.assertEqual(self.runs, i + 2)
          self.assertLessEqual(len(self.cache()), 2)

  def test_the_two_newest_outputs_are_kept(self):
    game = os.path.join(self.app, "src", "game", "game.ts")
    for text in ("a", "b", "a", "c", "a"):
      _write(game, text)
      roots = [a.root for a in self.run_compilers()[0].app_assets]
      self.assertIn(os.path.basename(roots[0]), self.cache())
    self.assertEqual(len(self.cache()), 2)
    self.assertEqual(self.runs, 3)

  def test_a_failed_command_leaves_nothing_and_its_stderr_is_untouched(self):
    self.write_command(
        "put partial.js x\n"
        "printf 'src/game/game.ts:3:1: no such ship\\n' >&2\n"
        "exit 3\n"
    )
    packages = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )
    with tempfile.TemporaryFile(mode="w+", encoding="utf-8") as err:
      sys.stderr.flush()
      saved_stderr = os.dup(2)
      try:
        os.dup2(err.fileno(), 2)
        with self.assertRaisesRegex(
            nvp.PackageError, "@aether/lottie: asset compiler exited with 3"
        ):
          nvp.run_asset_compilers(packages, {}, self.app, log=self.logs.append)
      finally:
        sys.stderr.flush()
        os.dup2(saved_stderr, 2)
        os.close(saved_stderr)
      err.seek(0)
      self.assertEqual(err.read(), "src/game/game.ts:3:1: no such ship\n")
    self.assertEqual(self.cache(), [])

  def test_a_command_that_cannot_start_is_an_error(self):
    manifest = _manifest(
        asset_compilers=[
            {"match": ["src/**/*.ts"], "command": ["aether-no-such-command"]}
        ]
    )
    _write(os.path.join(self.root, nvp.MANIFEST_NAME), json.dumps(manifest))
    with self.assertRaisesRegex(nvp.PackageError, "failed to start"):
      self.run_compilers()
    self.assertEqual(self.cache(), [])

  def test_third_party_packages_need_opt_in(self):
    package = dataclasses.replace(
        nvp.load_package(self.root, {"first_party": "*"}),
        name="@acme/game",
        source={"npm": "^1"},
    )
    with self.assertRaisesRegex(nvp.PackageError, '"allow_build": true'):
      self.run_compilers(packages=[package])
    self.assertEqual(self.runs, 0)
    config = {"native_views": {"@acme/game": {"npm": "^1", "allow_build": True}}}
    self.run_compilers(config, packages=[package])
    self.assertEqual(self.runs, 1)
    # Nothing to compile needs no permission.
    shutil.rmtree(os.path.join(self.app, "src", "game"))
    self.run_compilers(packages=[package])

  def test_links_out_of_the_app_or_the_output_are_rejected(self):
    outside = os.path.join(self.tmp, "outside.ts")
    _write(outside, "outside")
    self.write_command(f'ln -s {shlex.quote(outside)} "$out/a.js"\n')
    with self.assertRaisesRegex(nvp.PackageError, "not a regular file"):
      self.run_compilers()
    self.assertEqual(self.cache(), [])
    os.symlink(outside, os.path.join(self.app, "src", "game", "link.ts"))
    with self.assertRaisesRegex(nvp.PackageError, "links outside the app"):
      self.run_compilers()

  def test_the_command_gets_the_compiler(self):
    home = os.path.join(self.tmp, "home")
    compiler = os.path.join(home, "bin", "aether_compiler_cli")
    _write(compiler, "#!/bin/sh\n")
    os.chmod(compiler, 0o755)
    self.write_command('put env.txt "$AETHER_COMPILER"\n')
    with mock.patch.dict(os.environ, {"AETHER_HOME": home}):
      os.environ.pop("AETHER_COMPILER", None)
      assets = self.run_compilers()[0].app_assets[0]
    with open(os.path.join(assets.root, "env.txt"), encoding="utf-8") as f:
      self.assertEqual(f.read(), compiler)

  def test_manifest_is_validated(self):
    good = {"match": ["src/**"], "command": ["x"]}
    self.assertEqual(
        nvp.validate_manifest(_manifest(asset_compilers=[good])), []
    )
    for value, expected in (
        ([], "must be a non-empty list"),
        (["x"], "asset_compilers[0] must be an object"),
        ([{**good, "outputs": []}], "unknown field 'outputs'"),
        ([{**good, "match": []}], "'match' must be"),
        ([{**good, "match": ["/etc/*"]}], "'match' must be"),
        ([{**good, "match": ["../**"]}], "'match' must be"),
        ([{**good, "command": "node x"}], "'command' must be"),
        ([{**good, "inputs": ["../x"]}], "'inputs' must be"),
        ([{**good, "exclude": {"tv": []}}], "unknown platform 'exclude.tv'"),
        ([{**good, "exclude": {"ios": "x"}}], "'exclude.ios' must be"),
    ):
      with self.subTest(value=value):
        errors = nvp.validate_manifest(_manifest(asset_compilers=value))
        self.assertTrue(any(expected in e for e in errors), errors)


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
        self.first_party,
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
                    "vendor/player.js",
                    "node_modules/p/player.js",
                ],
                "bundle.js": ["${NVP_TEST_BUNDLE}", "node_modules/b/bundle.js"],
                "missing.js": ["nowhere/missing.js"],
            },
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
            ),
        ],
    )
    self.assertEqual(missing, ["missing.js"])
    os.environ["NVP_TEST_BUNDLE"] = ""
    found, _ = pkg.web_vendor([ws])
    self.assertNotIn("bundle.js", [rel for _, rel in found])

  def test_build_provided_vendor_files_come_first(self):
    root = self.make_first_party(
        web={
            "entry": "web/lottie_view.mjs",
            "vendor": {
                "engine.js": ["node_modules/e/engine.js"],
                "other.js": ["node_modules/o/other.js"],
            },
        }
    )
    ws = os.path.join(self.tmp, "ws")
    _write(os.path.join(ws, "node_modules", "e", "engine.js"), "npm")
    _write(os.path.join(ws, "node_modules", "o", "other.js"), "npm")
    built = os.path.join(self.tmp, "out", "engine.min.js")
    _write(built, "built")
    vendor_json = os.path.join(self.tmp, "vendor.json")
    pkg = nvp.load_package(root, {})
    _write(
        vendor_json,
        json.dumps({
            pkg.name: {"engine.js": built, "other.js": "/does/not/exist.js"},
            "@other/pkg": {"engine.js": "/elsewhere.js"},
        }),
    )
    os.environ["AETHER_NATIVE_VIEW_VENDOR"] = vendor_json
    self.addCleanup(os.environ.pop, "AETHER_NATIVE_VIEW_VENDOR", None)
    found, missing = pkg.web_vendor([ws])
    # The built file wins; a missing built file falls back to the manifest.
    self.assertEqual(
        found,
        [
            (built, "engine.js"),
            (os.path.join(ws, "node_modules", "o", "other.js"), "other.js"),
        ],
    )
    self.assertEqual(missing, [])
    _write(vendor_json, "not json")
    self.assertEqual(nvp.vendor_overrides(), {})

  def test_vendor_must_be_a_map_of_lists(self):
    errors = nvp.validate_manifest(
        _manifest(web={"entry": "w.mjs", "vendor": {"a": "b"}})
    )
    self.assertTrue(any("web.vendor" in e for e in errors), errors)

  def test_maven_repositories_and_local_spm_override(self):
    self.make_first_party(
        folder="engine",
        name="@aether/engine",
        component="Engine",
        android={
            "sources": ["android/*.kt"],
            "register": "x.registerEngine",
            "maven": ["com.github.example.engine:core:v1.0.0"],
            "maven_repositories": ["https://jitpack.io"],
        },
        ios={
            "sources": ["ios/*.swift"],
            "register": "registerEngine",
            "spm": [{
                "url": "https://github.com/example/engine.git",
                "from": "1.0.0",
                "product": "EngineKit",
                "local_path_env": "NVP_TEST_ENGINE_DIR",
            }],
        },
    )
    self.assertEqual(
        nvp.validate_manifest(
            json.load(
                open(
                    os.path.join(self.first_party, "engine", nvp.MANIFEST_NAME),
                    encoding="utf-8",
                )
            )
        ),
        [],
    )
    pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/engine": "^1"}}, self.first_party
    )
    self.assertEqual(nvp.gradle_repositories(pkgs), "https://jitpack.io\n")
    self.assertEqual(nvp.gradle_repositories([]), "")
    os.environ.pop("NVP_TEST_ENGINE_DIR", None)
    swift = nvp.swift_package_manifest(pkgs)
    self.assertIn(
        '.package(url: "https://github.com/example/engine.git", from: "1.0.0")',
        swift,
    )
    self.assertIn('.product(name: "EngineKit", package: "engine")', swift)
    os.environ["NVP_TEST_ENGINE_DIR"] = "/src/engine"
    self.addCleanup(os.environ.pop, "NVP_TEST_ENGINE_DIR", None)
    swift = nvp.swift_package_manifest(pkgs)
    self.assertIn('.package(path: "/src/engine")', swift)
    self.assertNotIn("github.com/example/engine", swift)
    self.assertIn('.product(name: "EngineKit", package: "engine")', swift)

  def test_gradle_and_swift_package_dependencies(self):
    self.make_first_party(
        android={
            "sources": ["android/*.kt"],
            "register": "x.registerLottie",
            "maven": ["com.airbnb.android:lottie-compose:6.4.1"],
        },
        ios={
            "sources": ["ios/*.swift"],
            "register": "registerLottie",
            "spm": [{
                "url": "https://github.com/airbnb/lottie-spm",
                "from": "4.6.0",
                "product": "Lottie",
            }],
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
    # The generated app compiles the SDK sources, so it takes the SDK's floor.
    self.assertIn('platforms: [.iOS("18.0"), .macOS("15.0")]', swift)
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
            ],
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
                    "local_helper": {"path": "../helper"},
                },
            }
        )
    )
    self.assertEqual(errors, [])

    bad_errors = nvp.validate_manifest(
        _manifest(
            flutter={
                "sources": ["flutter/*.dart"],
                "register": "registerLottie",
                "pubspec_deps": {"bad": 42},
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
        "client_version": {"flutter": "1.2.0", "web": "web"},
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


class ScriptModulesTest(_TempDirTest):

  def test_validation(self):
    good = _manifest(
        script_modules=[{
            "name": "@aether/lottie/engine",
            "sources": ["js/a.js", ["dist/b.js", "vendor/b.js"]],
            "limits": "limits.json",
            "kernel_extensions": ["@aether/lottie"],
            "platforms": ["android", "ios"],
        }],
        build={
            "command": ["make"],
            "outputs": ["dist/b.js"],
            "inputs": ["src/*"],
        },
    )
    self.assertEqual(nvp.validate_manifest(good), [])
    bad = _manifest(
        script_modules=[
            {"sources": [], "bogus": 1, "platforms": ["web"]},
            {"name": "bad name!", "sources": ["a.js"], "limits": 3},
            {"sources": ["a.js"], "kernel_extensions": "x"},
        ],
        build={"command": "make", "outputs": ["../escape.js"]},
    )
    joined = "\n".join(nvp.validate_manifest(bad))
    for needle in [
        "script_modules[0]: unknown field 'bogus'",
        "script_modules[0]: 'sources'",
        "script_modules[0]: 'platforms'",
        "script_modules[1]: 'name'",
        "script_modules[1]: 'limits'",
        "script_modules[2]: duplicate module name '@aether/lottie'",
        "script_modules[2]: 'kernel_extensions'",
        "'build.command'",
        "'build.outputs' must stay inside the package",
    ]:
      self.assertIn(needle, joined)

  def _package(self, **overrides):
    root = self.make_first_party(**overrides)
    _write(os.path.join(root, "js", "engine.js"), "globalThis.a = 1;")
    _write(
        os.path.join(root, "engine-requirements.json"),
        json.dumps({"runtimeLimits": {"loopIterationLimit": 250000}}),
    )
    return nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/lottie": "^1"}}, self.first_party
    )

  def test_stage_writes_index_and_sources(self):
    vendor = os.path.join(self.tmp, "ws", "vendor", "bundle.js")
    _write(vendor, "globalThis.b = 2;")
    pkgs = self._package(
        script_modules=[
            {
                "name": "@aether/lottie/engine",
                "sources": [
                    "js/engine.js",
                    ["dist/missing.js", "vendor/bundle.js"],
                ],
                "limits": "engine-requirements.json",
                "kernel_extensions": ["@aether/lottie"],
            },
            {"sources": ["js/engine.js"], "platforms": ["ios"]},
        ],
    )
    dest = os.path.join(self.tmp, "assets")
    index_path = nvp.stage_script_modules(
        pkgs, "android", dest, [os.path.join(self.tmp, "ws")]
    )
    with open(index_path) as f:
      index = json.load(f)
    self.assertEqual(index["version"], 1)
    (module,) = index["modules"]
    self.assertEqual(module["name"], "@aether/lottie/engine")
    self.assertEqual(module["kernel_extensions"], ["@aether/lottie"])
    self.assertEqual(
        module["limits"]["runtimeLimits"]["loopIterationLimit"], 250000
    )
    self.assertEqual(len(module["sources"]), 2)
    for rel in module["sources"]:
      self.assertTrue(rel.startswith("aether_script_modules/"))
      self.assertNotIn("..", rel)
    with open(os.path.join(dest, module["sources"][1])) as f:
      self.assertEqual(f.read(), "globalThis.b = 2;")
    # The iOS-only module stages for iOS, under the package's own name.
    ios_dest = os.path.join(self.tmp, "Resources")
    nvp.stage_script_modules(
        pkgs, "ios", ios_dest, [os.path.join(self.tmp, "ws")]
    )
    with open(os.path.join(ios_dest, nvp.SCRIPT_MODULES_INDEX)) as f:
      names = [m["name"] for m in json.load(f)["modules"]]
    self.assertEqual(names, ["@aether/lottie/engine", "@aether/lottie"])

  def test_stage_removes_stale_output_and_reports_missing_sources(self):
    pkgs = self._package()
    dest = os.path.join(self.tmp, "assets")
    _write(os.path.join(dest, nvp.SCRIPT_MODULES_INDEX), "{}")
    _write(os.path.join(dest, nvp.SCRIPT_MODULES_DIR, "old", "x.js"), "")
    self.assertIsNone(nvp.stage_script_modules(pkgs, "android", dest))
    self.assertFalse(
        os.path.exists(os.path.join(dest, nvp.SCRIPT_MODULES_INDEX))
    )
    self.assertFalse(os.path.exists(os.path.join(dest, nvp.SCRIPT_MODULES_DIR)))
    missing = self._package(script_modules=[{"sources": ["nope.js"]}])
    with self.assertRaisesRegex(nvp.PackageError, "source not found"):
      nvp.stage_script_modules(missing, "android", dest)

  def test_stages_script_module_chunks_and_rejects_invalid_chunk_ids(self):
    chunk_geo = os.path.join(self.tmp, "ws", "chunks", "geo.js")
    _write(chunk_geo, "globalThis.geoLoaded = true;")
    pkgs = self._package(
        script_modules=[
            {
                "name": "@aether/lottie/chunked",
                "sources": ["js/engine.js"],
                "chunks": {
                    "geo": [["missing.js", "chunks/geo.js"]],
                },
            }
        ],
    )
    dest = os.path.join(self.tmp, "chunk_assets")
    index_path = nvp.stage_script_modules(
        pkgs, "android", dest, [os.path.join(self.tmp, "ws")]
    )
    with open(index_path) as f:
      index = json.load(f)
    (module,) = index["modules"]
    self.assertIn("chunks", module)
    self.assertEqual(list(module["chunks"].keys()), ["geo"])
    geo_rel = module["chunks"]["geo"][0]
    self.assertTrue(geo_rel.startswith("aether_script_modules/"))
    with open(os.path.join(dest, geo_rel)) as f:
      self.assertEqual(f.read(), "globalThis.geoLoaded = true;")

    bad_manifest = dict(pkgs[0].manifest)
    bad_manifest["script_modules"] = [
        {"sources": ["js/engine.js"], "chunks": {"BAD_ID": ["js/engine.js"]}}
    ]
    errors = nvp.validate_manifest(bad_manifest, "test")
    self.assertTrue(any("invalid chunk id" in e for e in errors), errors)

  def test_builds_run_when_stale_and_need_opt_in_for_third_party(self):
    pkgs = self._package(
        build={
            "command": ["gen"],
            "outputs": ["dist/out.js"],
            "inputs": ["js/*"],
        }
    )
    calls = []

    def run(cmd, cwd, check):
      del check
      calls.append((cmd, cwd))
      _write(os.path.join(cwd, "dist", "out.js"), "x")
      return mock.Mock(returncode=0)

    self.assertEqual(
        nvp.run_package_builds(pkgs, {}, run=run, log=lambda _: None),
        ["@aether/lottie"],
    )
    self.assertEqual(calls, [(["gen"], pkgs[0].root)])
    # Up to date: no second run.
    os.utime(os.path.join(pkgs[0].root, "js", "engine.js"), (1, 1))
    self.assertEqual(
        nvp.run_package_builds(pkgs, {}, run=run, log=lambda _: None), []
    )
    # A failing command and a command that produces nothing both fail.
    os.remove(os.path.join(pkgs[0].root, "dist", "out.js"))
    with self.assertRaisesRegex(nvp.PackageError, "exited with 2"):
      nvp.run_package_builds(
          pkgs,
          {},
          run=lambda *a, **k: mock.Mock(returncode=2),
          log=lambda _: None,
      )
    with self.assertRaisesRegex(nvp.PackageError, "did not produce"):
      nvp.run_package_builds(
          pkgs,
          {},
          run=lambda *a, **k: mock.Mock(returncode=0),
          log=lambda _: None,
      )
    # An npm package needs the app's opt-in.
    pkgs = [dataclasses.replace(pkgs[0], source={"npm": "^1"})]
    with self.assertRaisesRegex(nvp.PackageError, "allow_build"):
      nvp.run_package_builds(pkgs, {}, run=run, log=lambda _: None)
    cfg = {
        "native_views": {"@aether/lottie": {"npm": "^1", "allow_build": True}}
    }
    self.assertEqual(
        nvp.run_package_builds(pkgs, cfg, run=run, log=lambda _: None),
        ["@aether/lottie"],
    )


class CapabilitySecurityTest(_TempDirTest):
  """P3 capability-based security validation, resolution, and codegen."""

  def _make_three_live(self):
    return self.make_first_party(
        folder="three-live",
        name="@aether/three-live",
        version="1.2.2",
        component="ThreeLive",
        props={
            "code": {"type": "string"},
            "scriptSrc": {"type": "string", "format": "url"},
            "geminiLiveUrl": {"type": "string", "format": "url"},
            "sharedRoom": {"type": "string"},
            "allowRemoteSplats": {"type": "boolean"},
            "ar": {"type": "boolean"},
            "sharedRoomVoice": {"type": "boolean"},
            "xrHands": {"type": "string"},
            "persistentAnchors": {"type": "string"},
        },
        events={
            "onGesture": {"hand": "string"},
            "onTranscript": {"text": "string"},
        },
        capabilities={
            "scripts": {"props": ["code", "scriptSrc"]},
            "network": {
                "schemes": ["https", "wss"],
                "props": ["geminiLiveUrl", "sharedRoom"],
            },
            "remote_content": {"props": ["allowRemoteSplats"]},
            "camera": {"props": ["ar"]},
            "microphone": {
                "props": ["geminiLiveUrl", "sharedRoomVoice"],
                "events": ["onTranscript"],
            },
            "sensors": {"props": ["xrHands"], "events": ["onGesture"]},
            "storage": {"props": ["persistentAnchors"]},
        },
        security={
            "untrusted": {"allow": ["scripts"]},
            "network": ["https", "wss"],
        },
    )

  def test_manifest_capability_validation(self):
    bad = _manifest(
        props={"url": {"type": "string"}},
        events={"onLoad": {}},
        capabilities={
            "BadName": {"props": ["url"]},
            "network": {
                "schemes": ["https:"],
                "props": ["missingProp"],
                "events": ["missingEvent"],
                "extra": 1,
            },
        },
        security={"untrusted": {"allow": ["undeclared"], "extra": 2}},
    )
    joined = "\n".join(nvp.validate_manifest(bad))
    self.assertIn("capability name 'BadName'", joined)
    self.assertIn("capabilities.network: unknown field 'extra'", joined)
    self.assertIn("'missingProp' is not declared", joined)
    self.assertIn("'missingEvent' is not declared", joined)
    self.assertIn("capabilities.network.schemes", joined)
    self.assertIn("unknown field 'security.untrusted.extra'", joined)
    self.assertIn("lists undeclared capability 'undeclared'", joined)

  def test_default_narrowing_and_origin_gated_widening(self):
    self._make_three_live()
    # Default: untrusted routes get `scripts` only and are not wholesale-blocked.
    (pkg,) = nvp.resolve_app_packages(
        self.app,
        {"native_views": {"@aether/three-live": "^1.2"}},
        self.first_party,
    )
    self.assertEqual(pkg.untrusted_allow, ("scripts",))
    self.assertFalse(pkg.untrusted_blocked)
    self.assertEqual(pkg.network_schemes(), ("https", "wss"))

    # Narrowing to zero capabilities (or `"blocked"`) is always allowed.
    (narrowed,) = nvp.resolve_app_packages(
        self.app,
        {
            "native_views": {
                "@aether/three-live": {
                    "version": "^1.2",
                    "untrusted": {"allow": []},
                }
            }
        },
        self.first_party,
    )
    self.assertEqual(narrowed.untrusted_allow, ())
    self.assertFalse(narrowed.untrusted_blocked)

    (blocked,) = nvp.resolve_app_packages(
        self.app,
        {
            "native_views": {
                "@aether/three-live": {
                    "version": "^1.2",
                    "untrusted": "blocked",
                }
            }
        },
        self.first_party,
    )
    self.assertTrue(blocked.untrusted_blocked)

    # Widening non-origin-sensitive capabilities (`sensors`, `storage`) works without `origins`.
    (widened_safe,) = nvp.resolve_app_packages(
        self.app,
        {
            "native_views": {
                "@aether/three-live": {
                    "version": "^1.2",
                    "untrusted": {"allow": ["scripts", "sensors", "storage"]},
                }
            }
        },
        self.first_party,
    )
    self.assertEqual(
        widened_safe.untrusted_allow, ("scripts", "sensors", "storage")
    )

    # Widening `camera`, `microphone`, or `network` without `origins` fails.
    for cap in ("camera", "microphone", "network"):
      with self.assertRaisesRegex(nvp.PackageError, "origins"):
        nvp.resolve_app_packages(
            self.app,
            {
                "native_views": {
                    "@aether/three-live": {
                        "version": "^1.2",
                        "untrusted": {"allow": ["scripts", cap]},
                    }
                }
            },
            self.first_party,
        )

    # Wildcard or path-bearing origins are rejected.
    for bad_origin in ("*", "https://*.example.com", "https://example.com/a"):
      with self.assertRaises(nvp.PackageError):
        nvp.resolve_app_packages(
            self.app,
            {
                "native_views": {
                    "@aether/three-live": {
                        "version": "^1.2",
                        "untrusted": {
                            "allow": ["scripts", "network"],
                            "origins": [bad_origin],
                        },
                    }
                }
            },
            self.first_party,
        )

    # Concrete origins permit widening `camera`, `microphone`, and `network`.
    (widened_net,) = nvp.resolve_app_packages(
        self.app,
        {
            "native_views": {
                "@aether/three-live": {
                    "version": "^1.2",
                    "untrusted": {
                        "allow": ["scripts", "network", "camera"],
                        "origins": [
                            "https://API.Example.com:443",
                            "wss://live.example.com:8443",
                        ],
                    },
                }
            }
        },
        self.first_party,
    )
    self.assertEqual(
        widened_net.untrusted_allow, ("camera", "network", "scripts")
    )
    self.assertEqual(
        widened_net.untrusted_origins,
        ("https://api.example.com", "wss://live.example.com:8443"),
    )

    # Registries and `native_views.json` stamp carry the resolved policy.
    kt = nvp.kotlin_registry([widened_net])
    self.assertIn('NativeViews.configurePolicy("ThreeLive"', kt)
    self.assertIn('untrustedAllow = setOf("camera", "network", "scripts")', kt)
    self.assertIn(
        'untrustedOrigins = setOf("https://api.example.com",'
        ' "wss://live.example.com:8443")',
        kt,
    )
    swift = nvp.swift_registry([widened_net])
    self.assertIn("import AetherUXSdk", swift)
    self.assertIn('NativeViews.configurePolicy("ThreeLive"', swift)
    stamp = nvp.stamp_data([widened_net], "web", "v1")
    self.assertEqual(stamp["untrusted_blocked"], [])
    self.assertEqual(
        stamp["policies"]["ThreeLive"]["untrusted_allow"],
        ["camera", "network", "scripts"],
    )
    self.assertEqual(
        stamp["policies"]["ThreeLive"]["untrusted_origins"],
        ["https://api.example.com", "wss://live.example.com:8443"],
    )


class FirstPartyPackagesTest(unittest.TestCase):
  """Every in-tree first-party package must load cleanly."""

  def test_all_first_party_manifests_load(self):
    root = os.path.join(_PROJECT_ROOT, "native_views")
    by_name = {}
    for folder in sorted(os.listdir(root)):
      path = os.path.join(root, folder)
      if os.path.isfile(os.path.join(path, nvp.MANIFEST_NAME)):
        with self.subTest(folder=folder):
          pkg = nvp.load_package(path, {"first_party": "*"})
          self.assertEqual(pkg.name, nvp.FIRST_PARTY_SCOPE + folder)
          by_name[pkg.name] = pkg
    # `@aether/three-live` runs scripts on untrusted routes and withholds sensitive capabilities.
    tl = by_name["@aether/three-live"]
    self.assertEqual(tl.untrusted_allow, ("scripts",))
    self.assertFalse(tl.untrusted_blocked)
    self.assertEqual(
        tl.manifest["android"]["maven"],
        [
            "com.github.google.three-live:runtime:v2.3.1",
            "com.github.google.three-live:arcore:v2.3.1",
            "com.github.google.three-live:filament:v2.3.1",
            "com.github.google.three-live:kernels:v2.3.1",
        ],
    )
    self.assertEqual(
        [d["product"] for d in tl.manifest["ios"]["spm"]],
        ["ThreeLiveRuntime", "ThreeLiveKernels"],
    )
    tl_spm = nvp.swift_package_manifest([tl])
    self.assertEqual(
        tl_spm.count("https://github.com/google/three-live.git"), 1
    )
    self.assertIn(
        '.product(name: "ThreeLiveRuntime", package: "three-live")', tl_spm
    )
    self.assertIn(
        '.product(name: "ThreeLiveKernels", package: "three-live")', tl_spm
    )
    self.assertNotIn("ThreeLiveCompiler", tl_spm)
    for net_pkg in ("@aether/lottie", "@aether/maps", "@aether/media-player"):
      self.assertEqual(by_name[net_pkg].untrusted_allow, ("network",))
      self.assertFalse(by_name[net_pkg].untrusted_blocked)

    ml = by_name["@aether/mermaid-live"]
    self.assertEqual(ml.component, "MermaidLive")
    self.assertEqual(ml.declared_capabilities(), ("diagrams",))
    self.assertEqual(ml.untrusted_allow, ("diagrams",))
    self.assertFalse(ml.untrusted_blocked)

    dl = by_name["@aether/d3-live"]
    self.assertEqual(dl.component, "D3Live")
    self.assertEqual(dl.declared_capabilities(), ("scripts",))
    self.assertEqual(dl.untrusted_allow, ("scripts",))
    self.assertFalse(dl.untrusted_blocked)
    self.assertNotIn("maven", dl.manifest["android"])
    self.assertNotIn("spm", dl.manifest["ios"])
    self.assertEqual(
        [m["name"] for m in dl.manifest["script_modules"]],
        ["@aether/d3-live"],
    )

  def test_d3_live_client_runtime_comes_from_its_manifest(self):
    fp_root = os.path.join(_PROJECT_ROOT, "native_views")
    with tempfile.TemporaryDirectory() as tmp:
      app_dir = os.path.join(tmp, "app")
      dist_dir = os.path.join(app_dir, "dist")
      os.makedirs(dist_dir, exist_ok=True)

      # The manifest's aot.client_runtime is "auto".
      pkgs_auto = nvp.resolve_app_packages(
          app_dir,
          {"native_views": {"@aether/d3-live": "^1.0"}},
          fp_root,
      )
      self.assertEqual(pkgs_auto[0].client_runtime, "auto")

      # Tier-1 route .pb without UINode.custom_type = "D3Live" ships 0 bytes.
      prose_pb = os.path.join(dist_dir, "index.pb")
      with open(prose_pb, "wb") as f:
        f.write(b"\x2a\x06D3Live")
      self.assertEqual(
          nvp.filter_client_runtime_packages(pkgs_auto, [dist_dir]), []
      )

      # Tier-3 route .pb with UINode.custom_type = "D3Live" retains D3Live.
      with open(prose_pb, "wb") as f:
        f.write(b"\xb2\x08\x06D3Live")
      self.assertEqual(
          len(nvp.filter_client_runtime_packages(pkgs_auto, [dist_dir])), 1
      )

      # The app config cannot override it.
      with self.assertRaisesRegex(nvp.PackageError, "unknown field"):
        nvp.resolve_app_packages(
            app_dir,
            {
                "native_views": {
                    "@aether/d3-live": {
                        "version": "^1.0",
                        "client_compiler": "disabled",
                    }
                }
            },
            fp_root,
        )

  def test_client_runtime_auto_enabled_and_disabled(self):
    fp_root = os.path.join(_PROJECT_ROOT, "native_views")
    with tempfile.TemporaryDirectory() as tmp:
      app_dir = os.path.join(tmp, "app")
      dist_dir = os.path.join(app_dir, "dist")
      os.makedirs(dist_dir, exist_ok=True)

      pkgs_auto = nvp.resolve_app_packages(
          app_dir,
          {"native_views": {"@aether/mermaid-live": "^1.0"}},
          fp_root,
      )
      self.assertEqual(pkgs_auto[0].client_runtime, "auto")
      # A package without `aot` always ships its client.
      pkgs_plain = nvp.resolve_app_packages(
          app_dir, {"native_views": {"@aether/lottie": "^1.0"}}, fp_root
      )
      self.assertEqual(pkgs_plain[0].client_runtime, "enabled")

      # Write a Tier-1 route .pb whose text_value (field 5, 0x2a) mentions
      # "MermaidLive" in prose, but has NO UINode.custom_type (field 134).
      prose_pb = os.path.join(dist_dir, "index.pb")
      with open(prose_pb, "wb") as f:
        f.write(b"\x2a\x0bMermaidLive")

      filtered_tier1 = nvp.filter_client_runtime_packages(pkgs_auto, [dist_dir])
      self.assertEqual(filtered_tier1, [])

      # `stage_web` under "auto" removes stale MermaidLive dir (0 client bytes),
      # while still writing dist/a2ui/catalog.json and aether_app.d.ts.
      stale_dir = os.path.join(dist_dir, "native_views", "MermaidLive")
      os.makedirs(stale_dir, exist_ok=True)
      with open(os.path.join(stale_dir, "stale.txt"), "w") as f:
        f.write("stale")
      nvp.stage_web(
          pkgs_auto,
          os.path.join(dist_dir, "native_views"),
          [fp_root],
          "v1",
          warn=lambda *_: None,
      )
      self.assertFalse(os.path.exists(stale_dir))
      self.assertTrue(
          os.path.isfile(os.path.join(dist_dir, "a2ui", "catalog.json"))
      )
      self.assertTrue(
          os.path.isfile(os.path.join(dist_dir, nvp.APP_DECLARATIONS_NAME))
      )

      # "enabled" stages MermaidLive even when only Tier-1 routes exist.
      pkgs_enabled = [
          dataclasses.replace(pkgs_auto[0], client_runtime="enabled")
      ]
      self.assertEqual(
          len(nvp.filter_client_runtime_packages(pkgs_enabled, [dist_dir])), 1
      )

      # Now write a Tier-3 route .pb containing
      # UINode.custom_type = "MermaidLive" (field 134, wire type 2 ->
      # 0xb2 0x08 0x0b "MermaidLive").
      with open(prose_pb, "wb") as f:
        f.write(b"\xb2\x08\x0bMermaidLive")
      self.assertEqual(
          len(nvp.filter_client_runtime_packages(pkgs_auto, [dist_dir])), 1
      )

      # "disabled" raises PackageError when any compiled .pb uses Tier-3
      # MermaidLive.
      pkgs_disabled = [
          dataclasses.replace(pkgs_auto[0], client_runtime="disabled")
      ]
      with self.assertRaisesRegex(
          nvp.PackageError, "client_runtime is 'disabled'"
      ):
        nvp.filter_client_runtime_packages(pkgs_disabled, [dist_dir])

  def test_aot_block_is_validated(self):
    base = {
        "name": "@acme/chart",
        "version": "1.0.0",
        "contract": "^3",
        "component": "Chart",
    }
    ok = dict(
        base,
        aot={
            "source": {"prop": "code"},
            "hit_events": [{"event": "onPick"}],
            "client_runtime": "auto",
        },
    )
    self.assertEqual(nvp.validate_manifest(ok), [])
    bad = dict(
        base,
        aot={
            "source": "code",
            "hit_events": ["onPick"],
            "client_runtime": "sometimes",
            "max_hit_regions": 0,
            "extra": 1,
        },
    )
    problems = "\n".join(nvp.validate_manifest(bad))
    for needle in (
        "aot.source",
        "aot.hit_events",
        "aot.client_runtime",
        "aot.max_hit_regions",
        "aot.extra",
    ):
      self.assertIn(needle, problems)

  def test_dialects_block_is_validated(self):
    base = {
        "name": "@acme/chart",
        "version": "1.0.0",
        "contract": "^3",
        "component": "Chart",
    }
    ok = dict(
        base,
        dialects={
            "swiftui": {"aliases": ["Plot"], "events": {"onTap": "onPick"}},
            "flutter": {
                "standalone_hint": "Use CustomPainter.",
                "literal_strings": ["zoom"],
                "default_args": {"width": "'100%'"},
                "constructors": {
                    "network": {
                        "args": [
                            {"from": 0, "to": "url"},
                            {
                                "from": "errorBuilder",
                                "to": "fallback",
                                "arrow_body": True,
                            },
                        ]
                    }
                },
            },
        },
    )
    self.assertEqual(nvp.validate_manifest(ok), [])
    bad = dict(
        base,
        dialects={
            "react": {},
            "swiftui": {"aliases": "Plot", "extra": 1},
            "flutter": {"events": {"onTap": 1}, "constructors": {"x": {}}},
        },
    )
    problems = "\n".join(nvp.validate_manifest(bad))
    for needle in (
        "dialects.react",
        "dialects.swiftui.aliases",
        "dialects.swiftui.extra",
        "dialects.flutter.events",
        "dialects.flutter.constructors.x",
    ):
      self.assertIn(needle, problems)

  def test_host_functions_validation_collisions_and_codegen(self):
    base = {
        "name": "@aether/three-live",
        "version": "2.0.1",
        "contract": "^3",
        "component": "ThreeLive",
        "capabilities": {"camera": {"props": []}},
        "android": {
            "sources": ["android/*.kt"],
            "register": "dev.ex.registerThreeLive",
            "register_host_functions": "dev.ex.registerThreeLiveHostFunctions",
        },
        "ios": {
            "sources": ["ios/*.swift"],
            "register": "registerThreeLive",
            "register_host_functions": "registerThreeLiveHostFunctions",
        },
    }
    ok = dict(
        base,
        host_functions={
            "threeLive.readCamera": {
                "description": "Reads camera pose.",
                "platforms": ["web", "android", "ios"],
                "params": {"viewId": {"type": "string"}},
                "returns": {"type": "object", "properties": {"orbit": "string"}},
            },
            "threeLive.activateAR": {
                "capability": "camera",
                "allowUntrusted": False,
                "platforms": ["web"],
            },
        },
    )
    self.assertEqual(nvp.validate_manifest(ok), [])

    bad = dict(
        base,
        host_functions={
            "aether.hack": {},
            "other.fn": {},
            "threeLive..bad": {},
            "noDot": {},
            "threeLive.badSpec": {
                "allowUntrusted": "yes",
                "capability": "unknown_cap",
                "platforms": ["web", "web"],
                "extra": 1,
                "params": {"1bad": "string"},
                "returns": 42,
            },
        },
    )
    problems = "\n".join(nvp.validate_manifest(bad))
    for needle in (
        "'aether.*' prefix is reserved",
        "must start with package namespace 'threeLive.'",
        "invalid host function id",
        "allowUntrusted: must be a boolean",
        "not declared in manifest 'capabilities'",
        "duplicate platform entries",
        "unknown field 'extra'",
        "invalid parameter name",
        "returns: must be a type string or schema object",
    ):
      self.assertIn(needle, problems)

    bad_ns = dict(base, host_functions_namespace="aether", host_functions={})
    self.assertIn("reserved", "\n".join(nvp.validate_manifest(bad_ns)))

    bad_sym = dict(
        base,
        android={
            "sources": ["a.kt"],
            "register": "r",
            "register_host_functions": "foo(); evil()",
        },
    )
    self.assertIn("valid symbol", "\n".join(nvp.validate_manifest(bad_sym)))
    for malformed in ("foo..bar", "foo.", ".foo", "1bad"):
      self.assertIn(
          "valid symbol",
          "\n".join(
              nvp.validate_manifest(
                  dict(
                      base,
                      android={
                          "sources": ["a.kt"],
                          "register": "r",
                          "register_host_functions": malformed,
                      },
                  )
              )
          ),
          malformed,
      )

    # Case-insensitive AETHER.foo and AETHER namespace are rejected.
    self.assertTrue(
        nvp.validate_manifest(dict(base, host_functions={"AETHER.foo": {}}))
    )
    self.assertTrue(
        nvp.validate_manifest(
            dict(base, host_functions_namespace="AETHER", host_functions={})
        )
    )

    # web.host_functions rejects traversal, absolute paths, and backslashes.
    for bad_whf in ("../evil.js", "/etc/passwd", "\\evil.js", "web\\host.js"):
      self.assertIn(
          "web.host_functions",
          "\n".join(
              nvp.validate_manifest(
                  dict(
                      base,
                      web={"entry": "web/web.html", "host_functions": bad_whf},
                  )
              )
          ),
          bad_whf,
      )

    # Flutter register_host_functions rejects path traversal and malformed package URIs.
    for bad_dart in (
        "a/../../evil.dart:fn",
        "../evil.dart:fn",
        "/abs/evil.dart:fn",
        "a\\evil.dart:fn",
        "package:foo/../bar.dart:fn",
        "package:foo:fn",
    ):
      self.assertIn(
          "flutter.register_host_functions",
          "\n".join(
              nvp.validate_manifest(
                  dict(
                      base,
                      flutter={
                          "sources": ["flutter/v.dart"],
                          "register": "registerV",
                          "register_host_functions": bad_dart,
                      },
                  )
              )
          ),
          bad_dart,
      )

    pkg_a = nvp.Package(
        name="@acme/alpha",
        version="1.0.0",
        component="Alpha",
        root="/tmp/a",
        manifest={
            "name": "@acme/alpha",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Alpha",
            "host_functions_namespace": "shared",
            "host_functions": {"shared.ping": {}},
        },
        source={"path": "./a"},
    )
    pkg_b = nvp.Package(
        name="@acme/beta",
        version="1.0.0",
        component="Beta",
        root="/tmp/b",
        manifest={
            "name": "@acme/beta",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Beta",
            "host_functions_namespace": "shared",
            "host_functions": {"shared.ping": {}},
        },
        source={"path": "./b"},
    )
    with self.assertRaisesRegex(nvp.PackageError, "shared.ping"):
      nvp._check_unique([pkg_a, pkg_b])

    pkg = nvp.Package(
        name="@aether/three-live",
        version="2.0.1",
        component="ThreeLive",
        root="/tmp/tl",
        manifest=ok,
        source={"first_party": "^2.0"},
    )
    kt = nvp.kotlin_registry([pkg])
    self.assertIn("import dev.ex.registerThreeLiveHostFunctions", kt)
    self.assertIn("registerThreeLiveHostFunctions()", kt)
    swift = nvp.swift_registry([pkg])
    self.assertIn("registerThreeLiveHostFunctions()", swift)
    dts = nvp.typescript_declarations([pkg])
    self.assertIn("export interface ThreeLiveHostFunctions", dts)
    self.assertIn('"threeLive.readCamera"', dts)
    self.assertIn("export type ThreeLiveHostFunctionId", dts)
    stamp = nvp.stamp_data([pkg], "android", "v1")
    self.assertIn("threeLive.readCamera", stamp["host_functions"])
    self.assertNotIn("threeLive.activateAR", stamp["host_functions"])
    self.assertFalse(stamp["host_functions"]["threeLive.readCamera"]["allowUntrusted"])


class WebPathConfinementTest(_TempDirTest):

  @staticmethod
  def _web_manifest(**overrides):
    m = _manifest(**overrides)
    m.pop("android", None)
    m.pop("ios", None)
    return m

  def test_manifest_rejects_traversal_abs_and_backslashes_in_web_entry_and_assets(self):
    base = self._web_manifest(name="@aether/demo", web={"entry": "web/web.html"})
    for bad in (
        "../evil.js",
        "a/../../evil.js",
        "/etc/passwd",
        "\\evil.js",
        "web\\a.js",
        ".",
        "./",
        "web/.",
        "C:evil.js",
    ):
      self.assertIn(
          "web.entry",
          "\n".join(nvp.validate_manifest(dict(base, web={"entry": bad}))),
          bad,
      )
      self.assertIn(
          "web.assets",
          "\n".join(
              nvp.validate_manifest(
                  dict(base, web={"entry": "web/web.html", "assets": [bad]})
              )
          ),
          bad,
      )
      self.assertIn(
          "web.vendor",
          "\n".join(
              nvp.validate_manifest(
                  dict(
                      base,
                      web={"entry": "web/web.html", "vendor": {bad: ["web/a.js"]}},
                  )
              )
          ),
          bad,
      )
    for bad_assets in ("web/*", ["web/*", ""], [123]):
      self.assertIn(
          "web.assets",
          "\n".join(
              nvp.validate_manifest(
                  dict(
                      base,
                      web={"entry": "web/web.html", "assets": bad_assets},
                  )
              )
          ),
      )

  def test_first_party_key_rejects_traversal_before_disk_lookup(self):
    for bad_key in ("@aether/../../outside", "@aether/.", "@aether/..", "@aether/a/b"):
      for spec in ("^1", {"version": "^1"}):
        with self.assertRaisesRegex(nvp.PackageError, "invalid package name"):
          nvp.resolve_app_packages(
              self.app,
              {"native_views": {bad_key: spec}},
              self.first_party,
          )

  def test_non_first_party_rejects_symlink_escape_in_web_entry_and_assets(self):
    secret = os.path.join(self.tmp, "secret.txt")
    _write(secret, "top-secret")

    # Escaping web.entry symlink via path source.
    entry_pkg = os.path.join(self.app, "packages", "entry_escape")
    _write(
        os.path.join(entry_pkg, "aether_native_view.json"),
        json.dumps(
            self._web_manifest(name="local/EntryEscape", web={"entry": "web/web.js"})
        ),
    )
    os.makedirs(os.path.join(entry_pkg, "web"), exist_ok=True)
    os.symlink(secret, os.path.join(entry_pkg, "web", "web.js"))
    with self.assertRaisesRegex(nvp.PackageError, "web entry escapes package root"):
      nvp.load_package(entry_pkg, {"path": "./packages/entry_escape"})

    # Escaping web.entry via symlinked parent directory.
    outside_dir = os.path.join(self.tmp, "outside_dir")
    _write(os.path.join(outside_dir, "web.js"), "export default 'leak';")
    _write(os.path.join(outside_dir, "nested.txt"), "leaked")
    parent_escape_pkg = os.path.join(self.app, "packages", "parent_escape")
    _write(
        os.path.join(parent_escape_pkg, "aether_native_view.json"),
        json.dumps(
            self._web_manifest(name="local/ParentEscape", web={"entry": "web/web.js"})
        ),
    )
    os.symlink(outside_dir, os.path.join(parent_escape_pkg, "web"))
    with self.assertRaisesRegex(nvp.PackageError, "web entry escapes package root"):
      nvp.load_package(parent_escape_pkg, {"path": "./packages/parent_escape"})

    # Symlinked manifest must not widen non-first_party reads to arbitrary sibling secrets.
    manifest_escape_pkg = os.path.join(self.app, "packages", "manifest_escape")
    _write(
        os.path.join(outside_dir, "aether_native_view.json"),
        json.dumps(
            self._web_manifest(name="@acme/manifest-escape", web={"entry": "web/web.js"})
        ),
    )
    os.makedirs(os.path.join(manifest_escape_pkg, "web"), exist_ok=True)
    os.symlink(
        os.path.join(outside_dir, "aether_native_view.json"),
        os.path.join(manifest_escape_pkg, "aether_native_view.json"),
    )
    os.symlink(
        os.path.join(outside_dir, "nested.txt"),
        os.path.join(manifest_escape_pkg, "web", "web.js"),
    )
    with self.assertRaisesRegex(nvp.PackageError, "web entry escapes package root"):
      nvp.load_package(manifest_escape_pkg, {"path": "./packages/manifest_escape"})
    with self.assertRaisesRegex(nvp.PackageError, "web entry escapes package root"):
      nvp.load_package(manifest_escape_pkg, {"npm": "1.0.0"})

    # Implicit legacy package rejects escaping symlink even on path source.
    implicit_escape = os.path.join(self.app, "packages", "ImplicitEscape")
    os.makedirs(implicit_escape, exist_ok=True)
    os.symlink(secret, os.path.join(implicit_escape, "web.html"))
    with self.assertRaisesRegex(nvp.PackageError, "web entry escapes package root"):
      nvp.load_package(implicit_escape, {"path": "./packages/ImplicitEscape"})

    # Escaping web.assets file symlink and symlinked directory via git/npm source.
    asset_pkg = os.path.join(self.app, "packages", "asset_escape")
    _write(
        os.path.join(asset_pkg, "aether_native_view.json"),
        json.dumps(
            self._web_manifest(
                name="@acme/asset-escape",
                web={"entry": "web/web.js", "assets": ["assets/**"]},
            )
        ),
    )
    _write(os.path.join(asset_pkg, "web", "web.js"), "export default {};")
    os.makedirs(os.path.join(asset_pkg, "assets"), exist_ok=True)
    os.symlink(secret, os.path.join(asset_pkg, "assets", "leak.txt"))
    with self.assertRaisesRegex(nvp.PackageError, "web asset escapes package root"):
      nvp.load_package(asset_pkg, {"npm": "1.0.0"})

    os.remove(os.path.join(asset_pkg, "assets", "leak.txt"))
    os.symlink(outside_dir, os.path.join(asset_pkg, "assets", "sub"))
    with self.assertRaisesRegex(nvp.PackageError, "web asset escapes package root"):
      nvp.load_package(asset_pkg, {"git": "https://example.invalid/repo.git"})

    # stage_web rejects traversing vendor destination even if constructed directly.
    vendor_pkg_dir = os.path.join(self.tmp, "vendor_escape_pkg")
    _write(os.path.join(vendor_pkg_dir, "web.js"), "export default 1;")
    bad_vendor_pkg = nvp.Package(
        name="local/VendorEscape",
        version="1.0.0",
        component="VendorEscape",
        root=vendor_pkg_dir,
        manifest=self._web_manifest(
            name="local/VendorEscape",
            component="VendorEscape",
            web={"entry": "web.js", "vendor": {"../../escaped.js": ["web.js"]}},
        ),
        source={"path": "./vendor_escape_pkg"},
    )
    with self.assertRaisesRegex(nvp.PackageError, "escapes dist directory"):
      nvp.stage_web([bad_vendor_pkg], os.path.join(self.tmp, "dist", "nv"), [], client_version="v1")

  def test_first_party_cas_symlinks_and_runfiles_symlinks_still_stage(self):
    # First-party packages built with per-file symlinks to CAS dirs load and stage.
    cas = os.path.join(self.tmp, "cas")
    pkg_dir = os.path.join(self.first_party, "cas-demo")
    os.makedirs(os.path.join(pkg_dir, "web", "extra"), exist_ok=True)
    real_manifest = os.path.join(cas, "blob_m")
    real_entry = os.path.join(cas, "blob_e")
    real_hf = os.path.join(cas, "blob_h")
    real_asset = os.path.join(cas, "blob_a")
    _write(
        real_manifest,
        json.dumps(
            self._web_manifest(
                name="@aether/cas-demo",
                component="CasDemo",
                web={
                    "entry": "web/web.js",
                    "host_functions": "web/hf.js",
                    "assets": ["web/extra/*"],
                },
            )
        ),
    )
    _write(real_entry, "export default 1;")
    _write(real_hf, "export const hf = 1;")
    _write(real_asset, "asset-bytes")
    os.symlink(real_manifest, os.path.join(pkg_dir, "aether_native_view.json"))
    os.symlink(real_entry, os.path.join(pkg_dir, "web", "web.js"))
    os.symlink(real_hf, os.path.join(pkg_dir, "web", "hf.js"))
    os.symlink(real_asset, os.path.join(pkg_dir, "web", "extra", "data.bin"))

    pkgs = nvp.resolve_app_packages(
        self.app, {"native_views": {"@aether/cas-demo": "^1"}}, self.first_party
    )
    self.assertEqual([p.name for p in pkgs], ["@aether/cas-demo"])
    dist_nv = os.path.join(self.tmp, "dist", "native_views")
    nvp.stage_web(pkgs, dist_nv, [], client_version="v1")
    self.assertTrue(os.path.isfile(os.path.join(dist_nv, "CasDemo", "web.js")))
    self.assertTrue(os.path.isfile(os.path.join(dist_nv, "CasDemo", "web", "hf.js")))
    self.assertTrue(
        os.path.isfile(os.path.join(dist_nv, "CasDemo", "web", "extra", "data.bin"))
    )

    # Path package with Bazel runfiles-style symlinks pointing to same real pkg dir.
    real_pkg = os.path.join(self.tmp, "real_runfiles_pkg")
    runfiles_pkg = os.path.join(self.tmp, "runfiles_view")
    os.makedirs(os.path.join(runfiles_pkg, "web"), exist_ok=True)
    _write(
        os.path.join(real_pkg, "aether_native_view.json"),
        json.dumps(
            self._web_manifest(
                name="local/RunfilesPkg",
                component="RunfilesPkg",
                web={"entry": "web/web.js", "assets": ["web/style.css"]},
            )
        ),
    )
    _write(os.path.join(real_pkg, "web", "web.js"), "export default 2;")
    _write(os.path.join(real_pkg, "web", "style.css"), "body{}")
    os.symlink(
        os.path.join(real_pkg, "aether_native_view.json"),
        os.path.join(runfiles_pkg, "aether_native_view.json"),
    )
    os.symlink(
        os.path.join(real_pkg, "web", "web.js"),
        os.path.join(runfiles_pkg, "web", "web.js"),
    )
    os.symlink(
        os.path.join(real_pkg, "web", "style.css"),
        os.path.join(runfiles_pkg, "web", "style.css"),
    )
    loaded = nvp.load_package(runfiles_pkg, {"path": "./runfiles_view"})
    nvp.stage_web([loaded], dist_nv, [], client_version="v1")
    self.assertTrue(os.path.isfile(os.path.join(dist_nv, "RunfilesPkg", "web.js")))

    # Implicit legacy package (no manifest) in a Bazel sandbox/runfiles tree still stages.
    real_implicit = os.path.join(self.tmp, "src", "native_views", "CustomCard")
    sandbox_implicit = os.path.join(self.tmp, "sandbox", "src", "native_views", "CustomCard")
    os.makedirs(sandbox_implicit, exist_ok=True)
    _write(os.path.join(real_implicit, "web.html"), "<div>card</div>")
    _write(os.path.join(real_implicit, "web.css"), ".card{}")
    os.symlink(
        os.path.join(real_implicit, "web.html"),
        os.path.join(sandbox_implicit, "web.html"),
    )
    os.symlink(
        os.path.join(real_implicit, "web.css"),
        os.path.join(sandbox_implicit, "web.css"),
    )
    source = {"path": "./src/native_views/CustomCard"}
    # A same-named folder elsewhere is still outside the package.
    with self.assertRaisesRegex(nvp.PackageError, "escapes package root"):
      nvp.load_package(sandbox_implicit, source)
    implicit_pkg = nvp.load_package(sandbox_implicit, source, hermetic=True)
    nvp.stage_web([implicit_pkg], dist_nv, [], client_version="v1")
    self.assertTrue(os.path.isfile(os.path.join(dist_nv, "CustomCard", "web.html")))
    self.assertTrue(os.path.isfile(os.path.join(dist_nv, "CustomCard", "web.css")))


  def test_hermetic_stager_accepts_local_packages_linked_to_a_store(self):
    # Every file of the app is a link to an unrelated name, as in a Bazel action.
    store = os.path.join(self.tmp, "store")
    files = {
        "aether_app_config.json": json.dumps({
            "native_views": {
                "./src/native_views/Card": {},
                "./packages/gauge": {},
            }
        }),
        "src/native_views/Card/web.html": "<div>card</div>",
        "src/native_views/Card/web.css": ".card{}",
        "packages/gauge/aether_native_view.json": json.dumps(
            self._web_manifest(
                name="@acme/gauge",
                component="Gauge",
                web={
                    "entry": "web/g.js",
                    "host_functions": "web/h.js",
                    "assets": ["web/*.css"],
                },
            )
        ),
        "packages/gauge/web/g.js": "export default 1;",
        "packages/gauge/web/h.js": "export const h = 1;",
        "packages/gauge/web/g.css": ".g{}",
    }
    for i, (rel, content) in enumerate(files.items()):
      blob = os.path.join(store, f"{i:02x}", "blob")
      _write(blob, content)
      link = os.path.join(self.app, rel)
      os.makedirs(os.path.dirname(link), exist_ok=True)
      os.symlink(blob, link)
    config = json.loads(files["aether_app_config.json"])
    os.makedirs(self.first_party, exist_ok=True)

    # A developer build still refuses links that leave the package.
    with self.assertRaisesRegex(nvp.PackageError, "escapes package root"):
      nvp.resolve_app_packages(self.app, config, self.first_party)
    pkgs = nvp.resolve_app_packages(
        self.app, config, self.first_party, hermetic=True
    )
    self.assertEqual([p.component for p in pkgs], ["Gauge", "Card"])

    # Both commands the Bazel rules run use the hermetic mode.
    dist = os.path.join(self.tmp, "dist")
    with mock.patch.object(nvp, "reconcile_client_versions"):
      code = nvp.main([
          "stage-web",
          "--app",
          self.app,
          "--first-party",
          self.first_party,
          "--dist",
          dist,
      ])
    self.assertEqual(code, 0)
    for rel in ("Card/web.html", "Card/web.css", "Gauge/web.js",
                "Gauge/web/h.js", "Gauge/web/g.css"):
      self.assertTrue(
          os.path.isfile(os.path.join(dist, "native_views", rel)), rel
      )
    out = os.path.join(self.tmp, "views.d.ts")
    self.assertEqual(
        nvp.main([
            "declarations",
            "--app",
            self.app,
            "--first-party",
            self.first_party,
            "--out",
            out,
        ]),
        0,
    )
    with open(out, encoding="utf-8") as f:
      self.assertIn("Gauge", f.read())

    # Fetched packages are checked in every mode.
    for source in ({"npm": "1.0.0"}, {"git": "https://example.invalid/r.git"}):
      with self.assertRaisesRegex(nvp.PackageError, "escapes package root"):
        nvp.load_package(
            os.path.join(self.app, "packages", "gauge"), source, hermetic=True
        )


if __name__ == "__main__":
  unittest.main()
