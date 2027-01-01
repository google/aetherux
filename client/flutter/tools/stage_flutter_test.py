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

"""Unit tests for client/flutter/tools/stage_flutter.py."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import os
import shutil
import sys
import tempfile
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", "..", ".."))


def _load_module(name: str, path: str):
  spec = importlib.util.spec_from_file_location(name, path)
  if spec is None or spec.loader is None:
    raise ImportError(f"Module {name} not found at {path}")
  module = importlib.util.module_from_spec(spec)
  sys.modules[name] = module
  spec.loader.exec_module(module)
  return module


nvp = _load_module(
    "native_view_packages",
    os.path.join(_PROJECT_ROOT, "tools", "native_view_packages.py"),
)
stage_flutter = _load_module(
    "stage_flutter",
    os.path.join(_THIS_DIR, "stage_flutter.py"),
)


def _write(path: str, content: str | bytes) -> None:
  os.makedirs(os.path.dirname(path), exist_ok=True)
  mode = "wb" if isinstance(content, bytes) else "w"
  with open(path, mode) as f:
    f.write(content)


class StageFlutterTest(unittest.TestCase):

  def setUp(self) -> None:
    super().setUp()
    self.tmp = tempfile.mkdtemp()
    self.addCleanup(shutil.rmtree, self.tmp)
    self.app = os.path.join(self.tmp, "my_app")
    os.makedirs(self.app, exist_ok=True)

  def _quiet(self, fn, *args, **kwargs):
    with contextlib.redirect_stdout(io.StringIO()):
      return fn(*args, **kwargs)

  def test_ios_camera_usage_is_added_once(self) -> None:
    plist = os.path.join(self.tmp, "Info.plist")
    _write(
        plist,
        '<?xml version="1.0"?>\n<plist version="1.0">\n<dict>\n'
        "\t<key>CFBundleName</key>\n\t<string>app</string>\n</dict>\n</plist>\n",
    )
    self.assertTrue(stage_flutter.ensure_ios_camera_usage(plist))
    self.assertFalse(stage_flutter.ensure_ios_camera_usage(plist))
    with open(plist, encoding="utf-8") as f:
      content = f.read()
    self.assertEqual(content.count("<key>NSCameraUsageDescription</key>"), 1)
    self.assertIn("<key>CFBundleName</key>", content)
    self.assertFalse(
        stage_flutter.ensure_ios_camera_usage(os.path.join(self.tmp, "none"))
    )

  def test_agent_tools_are_staged_as_dart_descriptors(self) -> None:
    dist = os.path.join(self.tmp, "dist")
    dest = os.path.join(self.tmp, "flutter")
    tool = {
        "name": "search_flights",
        "wireName": "search_flights",
        "description": "Search for 'cheap' flights.",
        "executionScope": "foreground",
        "readOnlyHint": True,
        "parameters": [{
            "name": "origin",
            "wireName": "origin",
            "type": "string",
            "required": True,
        }],
        "routes": ["index"],
    }
    _write(
        os.path.join(dist, "_aether", "agent_tools.json"),
        json.dumps({"version": 1, "tools": [tool]}),
    )
    staged = self._quiet(
        stage_flutter.stage_flutter_agent_tools,
        dest,
        dist,
        project_root=_PROJECT_ROOT,
    )
    self.assertEqual([t["wireName"] for t in staged], ["search_flights"])
    path = os.path.join(dest, stage_flutter.FLUTTER_AGENT_TOOLS_FILE)
    with open(path, encoding="utf-8") as f:
      src = f.read()
    self.assertIn("import 'package:aether_flutter/aether_flutter.dart';", src)
    self.assertIn("static const List<AgentToolDescriptor> all", src)
    self.assertIn("description: 'Search for \\'cheap\\' flights.',", src)
    self.assertIn("readOnlyHint: true,", src)
    self.assertIn("required: true,", src)

    # No tools: the file goes away.
    os.remove(os.path.join(dist, "_aether", "agent_tools.json"))
    self.assertEqual(
        self._quiet(
            stage_flutter.stage_flutter_agent_tools,
            dest,
            dist,
            project_root=_PROJECT_ROOT,
        ),
        [],
    )
    self.assertFalse(os.path.exists(path))

  def test_flutter_core_library_follows_scripting(self) -> None:
    out_root = os.path.join(self.tmp, "out")
    core_dir = os.path.join(out_root, "client", "core", "flutter")
    _write(
        os.path.join(core_dir, "libaether_client_core_flutter_shared.so"),
        b"full",
    )
    _write(
        os.path.join(core_dir, "libaether_client_core_flutter_shared_lean.so"),
        b"lean",
    )
    dest_flutter = os.path.join(self.tmp, "flutter")
    native_dir = os.path.join(dest_flutter, "native")

    self.assertTrue(
        self._quiet(
            stage_flutter.stage_flutter_core_library,
            dest_flutter,
            out_root,
            False,
        )
    )
    self.assertEqual(
        os.listdir(native_dir),
        ["libaether_client_core_flutter_shared_lean.so"],
    )

    self.assertTrue(
        self._quiet(
            stage_flutter.stage_flutter_core_library,
            dest_flutter,
            out_root,
            True,
        )
    )
    self.assertEqual(
        os.listdir(native_dir),
        ["libaether_client_core_flutter_shared.so"],
    )

    os.remove(os.path.join(core_dir, "libaether_client_core_flutter_shared.so"))
    self.assertFalse(
        self._quiet(
            stage_flutter.stage_flutter_core_library,
            dest_flutter,
            out_root,
            True,
        )
    )
    self.assertEqual(os.listdir(native_dir), [])

  def test_stage_flutter_app_hydrates_package_and_keeps_dist_clean(
      self,
  ) -> None:
    # 1. Explicit manifest package WITH Flutter implementation + pubspec_deps,
    #    plus a fallback-only package WITHOUT Flutter implementation.
    first_party = os.path.join(self.tmp, "native_views")
    spark_dir = os.path.join(first_party, "sparkline")
    _write(
        os.path.join(spark_dir, "aether_native_view.json"),
        json.dumps({
            "name": "@aether/sparkline",
            "version": "1.4.0",
            "contract": "^3",
            "component": "Sparkline",
            "flutter": {
                "sources": ["flutter/**/*.dart"],
                "register": "registerSparkline",
                "pubspec_deps": {
                    "fl_chart": "^0.69.0",
                    "local_helper": {"path": "${SPARKLINE_HELPER_DIR}"},
                },
            },
            "security": {"untrusted_routes": "blocked"},
        }),
    )
    _write(
        os.path.join(spark_dir, "flutter", "sparkline_view.dart"),
        "import"
        " 'package:monorepo.workspace.aether_ux.client.flutter.sdk/aether_flutter.dart';\nimport"
        " 'src/sparkline_math.dart';\nvoid registerSparkline(NativeViewRegistry"
        " r) { sparklineScale(); }\n",
    )
    _write(
        os.path.join(spark_dir, "flutter", "src", "sparkline_math.dart"),
        "double sparklineScale() => 1.0;\n",
    )

    web_only_dir = os.path.join(first_party, "web-badge")
    _write(
        os.path.join(web_only_dir, "aether_native_view.json"),
        json.dumps({
            "name": "@aether/web-badge",
            "version": "1.0.0",
            "contract": "^3",
            "component": "WebBadge",
            "web": {"entry": "web/badge.mjs"},
        }),
    )
    _write(os.path.join(web_only_dir, "web", "badge.mjs"), "export default {};")

    # 2. Implicit local view with `flutter.dart`.
    local_view_dir = os.path.join(
        self.app, "src", "native_views", "RatingStars"
    )
    _write(
        os.path.join(local_view_dir, "flutter.dart"),
        "import 'package:aether_flutter/aether_flutter.dart';\n"
        "void registerRatingStars(NativeViewRegistry r) {}\n",
    )
    _write(
        os.path.join(local_view_dir, "fallback.tsx"),
        "export default () => null;\n",
    )

    # 3. Host functions in `src/host_functions/flutter.dart`.
    _write(
        os.path.join(self.app, "src", "host_functions", "flutter.dart"),
        "import"
        " 'package:monorepo.workspace.aether_ux.client.flutter.sdk/aether_flutter.dart';\nfinal"
        " class AppHostFunctions {\n  static void registerAll(RuntimeController"
        " c) { /* custom */ }\n}\n",
    )

    os.environ["SPARKLINE_HELPER_DIR"] = "/opt/sparkline_helper"
    self.addCleanup(os.environ.pop, "SPARKLINE_HELPER_DIR", None)

    cfg = {
        "name": "DemoFlutterApp",
        "platforms": ["flutter", "web"],
        "default_route": "/dashboard",
        "client_version": {"flutter": "v9", "web": "v2"},
        "native_views": {
            "@aether/sparkline": "^1.0",
            "@aether/web-badge": "^1.0",
            "./src/native_views/RatingStars": {},
        },
    }
    pkgs = nvp.resolve_app_packages(self.app, cfg, first_party)

    # 4. Simulated `dist/` produced by `aether_bundler`.
    dist_dir = os.path.join(self.tmp, "dist")
    _write(os.path.join(dist_dir, "dashboard.pb"), b"DASHBOARD_PB")
    _write(os.path.join(dist_dir, "settings", "profile.pb"), b"PROFILE_PB")
    _write(
        os.path.join(dist_dir, "_aether", "bundles", "aether_seed.android.pb"),
        b"ANDROID_SEED",
    )
    _write(
        os.path.join(dist_dir, "_aether", "bundles", "aether_seed.ios.pb"),
        b"IOS_SEED",
    )
    _write(
        os.path.join(
            dist_dir, "_aether", "bundles", "bundle.android.latest.pb"
        ),
        b"ANDROID_BUNDLE",
    )
    _write(
        os.path.join(dist_dir, "_aether", "styles", "tokens.web.latest.pb"),
        b"WEB_TOKENS",
    )
    _write(
        os.path.join(dist_dir, "_aether", "styles", "tokens.ios.latest.pb"),
        b"IOS_TOKENS",
    )

    dest_flutter = os.path.join(self.tmp, "flutter_pkg")
    out_root = os.path.join(self.tmp, "out")
    self._quiet(
        stage_flutter.stage_flutter_app,
        self.app,
        dest_flutter,
        pkgs,
        cfg,
        project_root=_PROJECT_ROOT,
        out_root=out_root,
        dist_dir=dist_dir,
        scripting_enabled=True,
        mode="dev",
        clean=True,
    )

    # Verify pubspec.yaml path replacement and injected pubspec_deps.
    with open(
        os.path.join(dest_flutter, "pubspec.yaml"), encoding="utf-8"
    ) as f:
      pubspec = f.read()
    self.assertNotIn("{{AETHER_FLUTTER_SDK_PATH}}", pubspec)
    self.assertIn('fl_chart: "^0.69.0"', pubspec)
    self.assertIn('path: "/opt/sparkline_helper"', pubspec)
    self.assertIn('mobile_scanner: "^7.0.0"', pubspec)

    # The system camera stub points at the mobile_scanner implementation.
    with open(
        os.path.join(dest_flutter, "lib", "camera", "system_camera.dart"),
        encoding="utf-8",
    ) as f:
      self.assertIn("export 'mobile_scanner_camera.dart';", f.read())

    # Verify rewritten OSS SDK imports in staged harness, native views, and
    # host functions.
    for rel_dart in (
        "lib/aether_bundle.dart",
        "lib/camera/mobile_scanner_camera.dart",
        "lib/host/app_host_functions.dart",
        "lib/native/aether_sparkline/sparkline_view.dart",
        "lib/native/native_views_registry.dart",
    ):
      with open(os.path.join(dest_flutter, rel_dart), encoding="utf-8") as f:
        dart_src = f.read()
      self.assertNotIn(".client.flutter.sdk/", dart_src, rel_dart)
      self.assertIn(
          "package:aether_flutter/aether_flutter.dart", dart_src, rel_dart
      )
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                dest_flutter,
                "lib",
                "native",
                "aether_sparkline",
                "src",
                "sparkline_math.dart",
            )
        )
    )

    with open(
        os.path.join(
            dest_flutter, "lib", "native", "native_views_registry.dart"
        ),
        encoding="utf-8",
    ) as f:
      reg_src = f.read()
    self.assertIn(
        "registerSparkline(registry); // @aether/sparkline@1.4.0", reg_src
    )
    self.assertIn(
        "registerRatingStars(registry); // local/RatingStars@1.0.0", reg_src
    )
    self.assertNotIn("web-badge", reg_src)

    # Verify stamp & network config.
    with open(
        os.path.join(dest_flutter, "assets", "aether_native_views.json"),
        encoding="utf-8",
    ) as f:
      stamp = json.load(f)
    self.assertEqual(
        stamp,
        {
            "client_version": "v9",
            "contract": 4,
            "packages": {
                "@aether/sparkline": "1.4.0",
                "local/RatingStars": "1.0.0",
            },
            "untrusted_blocked": ["Sparkline"],
        },
    )

    with open(
        os.path.join(dest_flutter, "assets", "aether_network_config.json"),
        encoding="utf-8",
    ) as f:
      net = json.load(f)
    self.assertEqual(net["client_version"], "v9")
    self.assertEqual(net["default_route"], "/dashboard")
    self.assertEqual(net["mode"], "dev")

    # Verify assets staging & platform isolation: Flutter ships the seed and
    # tokens of each OS it runs on (no `.flutter.` set), and no route bundles
    # or web tokens.
    assets = os.path.join(dest_flutter, "assets")
    with open(os.path.join(assets, "aether", "seed.android.pb"), "rb") as f:
      self.assertEqual(f.read(), b"ANDROID_SEED")
    with open(os.path.join(assets, "aether", "seed.ios.pb"), "rb") as f:
      self.assertEqual(f.read(), b"IOS_SEED")
    self.assertFalse(os.path.exists(os.path.join(assets, "aether", "seed.pb")))
    with open(
        os.path.join(assets, "_aether", "styles", "tokens.ios.latest.pb"), "rb"
    ) as f:
      self.assertEqual(f.read(), b"IOS_TOKENS")
    for absent in (
        ("_aether", "bundles", "bundle.android.latest.pb"),
        ("_aether", "styles", "tokens.web.latest.pb"),
    ):
      self.assertFalse(os.path.exists(os.path.join(assets, *absent)), absent)
    with open(
        os.path.join(dest_flutter, "assets", "routes_manifest.json"),
        encoding="utf-8",
    ) as f:
      manifest = json.load(f)
    self.assertEqual(
        manifest["routes"],
        {
            "/dashboard": "assets/routes/dashboard.pb",
            "/settings/profile": "assets/routes/settings/profile.pb",
        },
    )

    # Decision 5: `dist/` must have ZERO `.dart` or `pubspec.yaml` files.
    for root, _, files in os.walk(dist_dir):
      for fname in files:
        self.assertFalse(
            fname.endswith(".dart") or fname == "pubspec.yaml",
            "Unexpected Flutter source/config in dist/:"
            f" {os.path.join(root, fname)}",
        )


  def test_stage_flutter_host_functions_multi_file_and_guards(self) -> None:
    host = os.path.join(self.app, "src", "host_functions")
    dest = os.path.join(self.tmp, "flutter_host_test")
    staged = os.path.join(dest, "lib", "host")

    # 1. File + companion directory + nested subdir + SDK import rewrite + stale cleanup.
    _write(
        os.path.join(host, "flutter.dart"),
        "import 'helpers.dart';\nfinal class AppHostFunctions { static void registerAll(c) {} }\n",
    )
    _write(
        os.path.join(host, "flutter", "helpers.dart"),
        "import 'package:monorepo.workspace.aether_ux.client.flutter.sdk/aether_flutter.dart';\n"
        "int helper() => 1;\n",
    )
    _write(
        os.path.join(host, "flutter", "sub", "deep.dart"),
        "String deep() => 'ok';\n",
    )
    _write(os.path.join(host, "flutter", "README.md"), "ignored\n")
    _write(os.path.join(staged, "old", "stale.dart"), "stale\n")

    self._quiet(stage_flutter.stage_flutter_host_functions, self.app, dest)
    with open(os.path.join(staged, "app_host_functions.dart"), encoding="utf-8") as f:
      self.assertIn("helpers.dart", f.read())
    with open(os.path.join(staged, "helpers.dart"), encoding="utf-8") as f:
      self.assertIn("package:aether_flutter/aether_flutter.dart", f.read())
    with open(os.path.join(staged, "sub", "deep.dart"), encoding="utf-8") as f:
      self.assertIn("deep()", f.read())
    self.assertFalse(os.path.exists(os.path.join(staged, "README.md")))
    self.assertFalse(os.path.exists(os.path.join(staged, "old", "stale.dart")))

    # 2. Collision: flutter.dart + flutter/app_host_functions.dart.
    _write(os.path.join(host, "flutter", "app_host_functions.dart"), "// dup\n")
    with self.assertRaisesRegex(ValueError, "collision"):
      stage_flutter.stage_flutter_host_functions(self.app, dest)

    # 3. Directory-only with app_host_functions.dart succeeds.
    os.remove(os.path.join(host, "flutter.dart"))
    self._quiet(stage_flutter.stage_flutter_host_functions, self.app, dest)
    with open(os.path.join(staged, "app_host_functions.dart"), encoding="utf-8") as f:
      self.assertEqual(f.read(), "// dup\n")
    self.assertTrue(os.path.isfile(os.path.join(staged, "helpers.dart")))

    # 4. Directory-only without app_host_functions.dart raises a clear error.
    os.remove(os.path.join(host, "flutter", "app_host_functions.dart"))
    with self.assertRaisesRegex(ValueError, "app_host_functions.dart"):
      stage_flutter.stage_flutter_host_functions(self.app, dest)

    # 5. Directory with only non-matching files writes the default stub.
    shutil.rmtree(os.path.join(host, "flutter"))
    _write(os.path.join(host, "flutter", "README.md"), "empty\n")
    self._quiet(stage_flutter.stage_flutter_host_functions, self.app, dest)
    with open(os.path.join(staged, "app_host_functions.dart"), encoding="utf-8") as f:
      self.assertEqual(f.read(), stage_flutter.dart_default_host_functions())

    # 6. Symlink escape is rejected without wiping previously staged files.
    sentinel = os.path.join(staged, "keep.dart")
    _write(sentinel, "// keep\n")
    outside = os.path.join(self.app, "src", "secret.dart")
    _write(outside, "// secret\n")
    os.symlink(outside, os.path.join(host, "flutter", "escape.dart"))
    with self.assertRaisesRegex(ValueError, "escapes"):
      stage_flutter.stage_flutter_host_functions(self.app, dest)
    self.assertTrue(os.path.isfile(sentinel))

    # 7. Cyclic directory symlink is rejected.
    os.unlink(os.path.join(host, "flutter", "escape.dart"))
    os.symlink(os.path.join(host, "flutter"), os.path.join(host, "flutter", "loop"))
    with self.assertRaisesRegex(ValueError, "cyclic"):
      stage_flutter.stage_flutter_host_functions(self.app, dest)

    # 8. Read-only staged directory/file is cleanly replaced on re-stage.
    os.unlink(os.path.join(host, "flutter", "loop"))
    os.chmod(sentinel, 0o444)
    os.chmod(staged, 0o555)
    self._quiet(stage_flutter.stage_flutter_host_functions, self.app, dest)
    self.assertFalse(os.path.exists(sentinel))

  def test_flutter_registry_emits_package_host_functions(self):
    pkg_dir = os.path.join(self.tmp, "native_views", "gauge")
    _write(
        os.path.join(pkg_dir, "aether_native_view.json"),
        json.dumps({
            "name": "@aether/gauge",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Gauge",
            "host_functions": {
                "gauge.read": {"platforms": ["flutter"]},
            },
            "flutter": {
                "sources": ["flutter/gauge.dart"],
                "register": "registerGauge",
                "register_host_functions": "registerGaugeHostFunctions",
            },
        }),
    )
    _write(
        os.path.join(pkg_dir, "flutter", "gauge.dart"),
        "void registerGauge(dynamic r) {}\n"
        "void registerGaugeHostFunctions(dynamic c) {}\n",
    )
    pkg = nvp.load_package(pkg_dir, {"first_party": "^1.0"})
    src = stage_flutter.dart_registry([pkg])
    self.assertIn("void registerAllNativeViews(NativeViewRegistry registry)", src)
    self.assertIn(
        "void registerAllNativeViewHostFunctions(RuntimeController controller)",
        src,
    )
    self.assertIn("_nv0.registerGauge(registry);", src)
    self.assertIn("_nv0.registerGaugeHostFunctions(controller);", src)
    empty = stage_flutter.dart_registry([])
    self.assertIn(
        "void registerAllNativeViewHostFunctions(RuntimeController controller)"
        " {}",
        empty,
    )

    # Reject path traversal in relative and package: Dart registration symbols.
    for bad_sym in (
        "a/../../evil.dart:fn",
        "../evil.dart:fn",
        "/abs/evil.dart:fn",
        "a\\b.dart:fn",
        "package:foo/../bar.dart:fn",
        "package:onlypkg:fn",
    ):
      bad_pkg = nvp.Package(
          name="@aether/bad",
          version="1.0.0",
          component="Bad",
          root=pkg_dir,
          manifest={
              "name": "@aether/bad",
              "version": "1.0.0",
              "contract": "^3",
              "component": "Bad",
              "flutter": {
                  "sources": ["flutter/gauge.dart"],
                  "register": "registerGauge",
                  "register_host_functions": bad_sym,
              },
          },
          source={"path": "./bad"},
      )
      with self.assertRaises(ValueError, msg=bad_sym):
        stage_flutter.dart_registry([bad_pkg])

    # Reject register_host_functions == register (incompatible Dart parameter types).
    same_pkg = nvp.Package(
        name="@aether/same",
        version="1.0.0",
        component="Same",
        root=pkg_dir,
        manifest={
            "name": "@aether/same",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Same",
            "flutter": {
                "sources": ["flutter/gauge.dart"],
                "register": "registerGauge",
                "register_host_functions": "registerGauge",
            },
        },
        source={"path": "./same"},
    )
    with self.assertRaisesRegex(ValueError, "must differ"):
      stage_flutter.dart_registry([same_pkg])


if __name__ == "__main__":
  unittest.main()
