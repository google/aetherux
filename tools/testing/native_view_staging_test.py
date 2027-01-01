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

"""The build tools stage native view packages from the resolver, not by scraping.

Covers tools/scaffolder.py (Android / iOS staging, registries, stamps, the
network config's client version) and tools/build_app.py (web staging), and
that a client version mismatch stops both.
"""

import contextlib
import importlib.util
import io
import json
import os
import shutil
import stat
import sys
import tempfile
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_TOOLS_DIR = os.path.dirname(_THIS_DIR)


def _load(name):
  spec = importlib.util.spec_from_file_location(
      name, os.path.join(_TOOLS_DIR, f"{name}.py")
  )
  if spec is None or spec.loader is None:
    raise ImportError(f"tools/{name}.py not found")
  module = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(module)
  return module


scaffolder = _load("scaffolder")
build_app = _load("build_app")
build_common = _load("build_common")
native_view_packages = _load("native_view_packages")


def _write(path, content):
  os.makedirs(os.path.dirname(path), exist_ok=True)
  with open(path, "w") as f:
    f.write(content)


class NativeViewStagingTest(unittest.TestCase):

  def setUp(self):
    super().setUp()
    self.tmp = tempfile.mkdtemp()
    self.addCleanup(shutil.rmtree, self.tmp)
    self.app = os.path.join(self.tmp, "app")
    views = os.path.join(self.app, "src", "native_views")
    _write(
        os.path.join(views, "MapView", "android.kt"),
        "package dev.example.views\n\nfun registerMapView() {}\n",
    )
    _write(
        os.path.join(views, "MapView", "ios.swift"),
        "func registerMapView() {}\n",
    )
    _write(
        os.path.join(views, "MapView", "web.html"), "<div class='map'></div>"
    )
    _write(os.path.join(views, "MapView", "web.css"), ".map{}")
    _write(os.path.join(views, "Card", "web.html"), "<div></div>")
    self.config = {"client_version": "v4"}

  def quietly(self, fn, *args):
    with contextlib.redirect_stdout(io.StringIO()) as out:
      result = fn(*args)
    return result, out.getvalue()

  def test_app_scripts_may_import_native_view_packages(self):
    kit = os.path.join(self.tmp, "kit")
    _write(
        os.path.join(kit, "aether_native_view.json"),
        json.dumps({
            "name": "@acme/kit",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Kit",
            "web": {"entry": "web.mjs"},
        }),
    )
    _write(os.path.join(kit, "web.mjs"), "")
    _write(
        os.path.join(self.app, "aether_app_config.json"),
        json.dumps({"native_views": {"../kit": {}}}),
    )
    _write(
        os.path.join(self.app, "src", "shared.ts"),
        "import {start} from '@acme/kit';\nexport const s = start();\n",
    )
    # Stands in for esbuild: writes its arguments where the script would go.
    esbuild = os.path.join(self.tmp, "esbuild")
    _write(
        esbuild,
        f"#!{sys.executable}\n"
        "import sys\n"
        "out = [a for a in sys.argv if a.startswith('--outfile=')][0]\n"
        "open(out.split('=', 1)[1], 'w').write('\\n'.join(sys.argv))\n",
    )
    os.chmod(esbuild, 0o755)
    dist = os.path.join(self.tmp, "dist")
    self.quietly(
        lambda: build_app.build_app(
            os.path.dirname(os.path.dirname(_THIS_DIR)),
            app_target=self.app,
            dist_dir=dist,
            esbuild_bin=esbuild,
            allow_download=False,
            minify=False,
        )
    )
    with open(os.path.join(dist, "shared.js"), encoding="utf-8") as f:
      self.assertIn("--external:@acme/kit", f.read().splitlines())

  def test_compiled_app_assets_are_staged_and_removed(self):
    kit = os.path.join(self.tmp, "kit")
    _write(
        os.path.join(kit, "aether_native_view.json"),
        json.dumps({
            "name": "@acme/kit",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Kit",
            "web": {"entry": "web.mjs"},
            "android": {"sources": ["*.kt"], "register": "x.registerKit"},
            "ios": {"sources": ["*.swift"], "register": "registerKit"},
            "asset_compilers": [{
                "match": ["src/scenes/*.ts"],
                "command": [
                    sys.executable,
                    "-c",
                    "import os, sys; d = sys.argv[4] + '/models';"
                    " os.mkdir(d); open(d + '/a.glb', 'w').close()",
                ],
            }],
        }),
    )
    for name, text in (("web.mjs", ""), ("K.kt", "package x"), ("K.swift", "")):
      _write(os.path.join(kit, name), text)
    scene = os.path.join(self.app, "src", "scenes", "a.ts")
    _write(scene, "export default 1;")
    config = {"native_views": {"../kit": {}}}
    staged = {
        scaffolder.stage_native_views_and_registry: (
            "android",
            "app/src/main/assets/aether_native_views/Kit/models/a.glb",
        ),
        scaffolder.stage_ios_native_views_and_registry: (
            "ios",
            "Resources/aether_native_views/Kit/models/a.glb",
        ),
        scaffolder.stage_macos_native_views_and_registry: (
            "macos",
            "Resources/aether_native_views/Kit/models/a.glb",
        ),
    }
    for present in (True, False):
      packages, _ = self.quietly(
          scaffolder.resolve_native_view_packages, self.app, config
      )
      for stage, (folder, rel) in staged.items():
        dest = os.path.join(self.tmp, folder)
        os.makedirs(dest, exist_ok=True)
        self.quietly(stage, self.app, dest, packages, config)
        self.assertEqual(os.path.isfile(os.path.join(dest, rel)), present, rel)
      if present:
        os.remove(scene)

  def test_android_and_ios_staging(self):
    packages, _ = self.quietly(
        scaffolder.resolve_native_view_packages, self.app, self.config
    )
    self.assertEqual(
        [p.name for p in packages], ["local/Card", "local/MapView"]
    )
    self.assertTrue(os.path.exists(os.path.join(self.app, "aether.lock.json")))

    android = os.path.join(self.tmp, "android")
    self.quietly(
        scaffolder.stage_native_views_and_registry,
        self.app,
        android,
        packages,
        self.config,
    )
    native = os.path.join(
        android,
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
    self.assertTrue(
        os.path.exists(os.path.join(native, "local_MapView", "android.kt"))
    )
    self.assertFalse(os.path.exists(os.path.join(native, "local_Card")))
    with open(os.path.join(native, "NativeViewsRegistry.kt")) as f:
      registry = f.read()
    self.assertIn("import dev.example.views.registerMapView", registry)
    self.assertIn("registerMapView() // local/MapView@1.0.0", registry)
    with open(
        os.path.join(
            android, "app", "src", "main", "assets", "aether_native_views.json"
        )
    ) as f:
      self.assertEqual(
          json.load(f),
          {
              "client_version": "v4",
              "contract": 3,
              "packages": {"local/MapView": "1.0.0"},
              "untrusted_blocked": [],
          },
      )

    self.assertTrue(
        os.path.exists(os.path.join(android, "app", "native_views.gradle.kts"))
    )

    ios = os.path.join(self.tmp, "ios")
    self.quietly(
        scaffolder.stage_ios_native_views_and_registry,
        self.app,
        ios,
        packages,
        self.config,
    )
    with open(os.path.join(ios, "Package.swift")) as f:
      self.assertIn('name: "AetherApp"', f.read())
    self.assertTrue(
        os.path.exists(
            os.path.join(ios, "Sources", "Native", "local_MapView", "ios.swift")
        )
    )
    with open(
        os.path.join(ios, "Sources", "Native", "NativeViewsRegistry.swift")
    ) as f:
      self.assertIn("registerMapView() // local/MapView@1.0.0", f.read())

  def _staged_host_functions(self):
    """Stages both platforms' host functions; returns their staged text."""
    android = os.path.join(self.tmp, "android")
    ios = os.path.join(self.tmp, "ios")
    self.quietly(scaffolder.stage_host_functions, self.app, android, "android")
    self.quietly(scaffolder.stage_host_functions, self.app, ios, "ios")
    kt = os.path.join(
        android,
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
    )
    swift = os.path.join(ios, "Sources", "Host", "AppHostFunctions.swift")
    with open(kt) as f_kt, open(swift) as f_swift:
      return f_kt.read(), f_swift.read()

  def _stage_templates(self):
    """Copies the real harness manifest and Info.plist into a staged app."""
    root = os.path.dirname(_TOOLS_DIR)
    android = os.path.join(self.tmp, "android")
    ios = os.path.join(self.tmp, "ios")
    manifest = os.path.join(
        android, "app", "src", "main", "AndroidManifest.xml"
    )
    os.makedirs(os.path.dirname(manifest), exist_ok=True)
    os.makedirs(ios, exist_ok=True)
    shutil.copyfile(
        os.path.join(
            root,
            "client",
            "android",
            "harness",
            "app",
            "src",
            "main",
            "AndroidManifest.xml",
        ),
        manifest,
    )
    shutil.copyfile(
        os.path.join(root, "client", "ios", "harness", "Info.plist"),
        os.path.join(ios, "Info.plist"),
    )
    return android, ios, manifest

  def _read(self, path):
    with open(path, encoding="utf-8") as f:
      return f.read()

  def test_open_links_are_claimed_only_by_a_developer_host(self):
    android, ios, manifest = self._stage_templates()
    plist = os.path.join(ios, "Info.plist")
    entitlements = os.path.join(ios, scaffolder.IOS_ENTITLEMENTS_FILE)
    template_manifest = self._read(manifest)
    template_plist = self._read(plist)
    dev_host = {"app_kind": "dev_host"}

    # An ordinary app claims nothing.
    with contextlib.redirect_stdout(io.StringIO()):
      scaffolder.stage_android_open_links(android, {})
      scaffolder.stage_ios_open_links(ios, {})
    self.assertEqual(self._read(manifest), template_manifest)
    self.assertEqual(self._read(plist), template_plist)
    self.assertFalse(os.path.exists(entitlements))

    # A developer host claims both link forms, on a single-task activity; restaging is stable.
    for _ in range(2):
      with contextlib.redirect_stdout(io.StringIO()):
        scaffolder.stage_android_open_links(android, dev_host)
        scaffolder.stage_ios_open_links(ios, dev_host)
    staged = self._read(manifest)
    self.assertEqual(staged.count('android:launchMode="singleTask"'), 1)
    self.assertEqual(staged.count('android:autoVerify="true"'), 1)
    self.assertIn('<data android:host="aetherux.dev" />', staged)
    self.assertIn('<data android:path="/open" />', staged)
    self.assertIn(
        '<data android:scheme="aetherux" android:host="open" />', staged
    )
    # The launcher filter is still there, ahead of the link filters.
    self.assertLess(
        staged.index("android.intent.category.LAUNCHER"),
        staged.index('android:autoVerify="true"'),
    )
    staged_plist = self._read(plist)
    self.assertEqual(staged_plist.count("<key>CFBundleURLTypes</key>"), 1)
    self.assertIn("<string>aetherux</string>", staged_plist)
    self.assertIn(
        "<string>applinks:aetherux.dev</string>", self._read(entitlements)
    )

    # An app that stops being a developer host gives every claim back.
    with contextlib.redirect_stdout(io.StringIO()):
      scaffolder.stage_android_open_links(android, {"app_kind": "app"})
      scaffolder.stage_ios_open_links(ios, {"app_kind": "app"})
    self.assertEqual(self._read(manifest), template_manifest)
    self.assertEqual(self._read(plist), template_plist)
    self.assertFalse(os.path.exists(entitlements))

  def test_viewfinder_module_is_staged_only_where_a_viewfinder_reads_barcodes(
      self,
  ):
    android, _, manifest = self._stage_templates()
    gradle = os.path.join(android, "app", "native_views.gradle.kts")
    _write(gradle, "// base\n")
    template_manifest = self._read(manifest)
    module = os.path.join(
        android,
        "app",
        "src",
        "main",
        "java",
        "com",
        "google",
        "aetherux",
        "viewfinder",
        "AetherViewfinderModule.kt",
    )
    dist = os.path.join(self.tmp, "viewfinder_dist")
    _write(os.path.join(dist, "routes", "index.pb"), "root")

    with contextlib.redirect_stdout(io.StringIO()):
      # 1. No screen reads barcodes: nothing staged.
      self.assertFalse(scaffolder.stage_android_viewfinder(android, {}, dist))
      self.assertEqual(self._read(manifest), template_manifest)
      self.assertEqual(self._read(gradle), "// base\n")
      self.assertFalse(os.path.exists(module))

      # 2. A screen with `onBarcodeScanned`: the module, CameraX, the
      #    unbundled decoder, and the camera permission, idempotently.
      _write(os.path.join(dist, "routes", "scan.pb"), "..onBarcodeScanned..")
      for _ in range(2):
        self.assertTrue(scaffolder.stage_android_viewfinder(android, {}, dist))
      self.assertTrue(os.path.isfile(module))
      gradle_text = self._read(gradle)
      self.assertEqual(
          gradle_text.count("play-services-mlkit-barcode-scanning"), 1
      )
      self.assertIn("androidx.camera:camera-view", gradle_text)
      self.assertNotIn("com.google.mlkit:barcode-scanning", gradle_text)
      staged = self._read(manifest)
      self.assertEqual(staged.count("android.permission.CAMERA"), 1)
      self.assertIn("com.google.mlkit.vision.DEPENDENCIES", staged)

      # 3. `bundled_decoder` swaps in the bundled decoder.
      bundled = {"android": {"scanner": {"bundled_decoder": True}}}
      scaffolder.stage_android_viewfinder(android, bundled, dist)
      gradle_text = self._read(gradle)
      self.assertIn("com.google.mlkit:barcode-scanning:17.3.0", gradle_text)
      self.assertNotIn("play-services-mlkit-barcode-scanning", gradle_text)
      self.assertNotIn(
          "com.google.mlkit.vision.DEPENDENCIES", self._read(manifest)
      )

      # 4. `viewfinder: false` wins over detection and gives everything back.
      off = {"android": {"scanner": {"viewfinder": False}}}
      self.assertFalse(scaffolder.stage_android_viewfinder(android, off, dist))
      self.assertEqual(self._read(manifest), template_manifest)
      self.assertEqual(self._read(gradle), "// base\n")
      self.assertFalse(os.path.exists(module))

      # 5. `viewfinder: true` stages it without any barcode screen.
      on = {"android": {"scanner": {"viewfinder": True}}}
      self.assertTrue(scaffolder.stage_android_viewfinder(android, on, ""))

  def test_media_staging_and_remote_playback_usage(self):
    android, ios, manifest = self._stage_templates()
    plist = os.path.join(ios, "Info.plist")
    gradle = os.path.join(android, "app", "native_views.gradle.kts")
    _write(gradle, "// base\n")
    template_manifest = self._read(manifest)
    template_plist = self._read(plist)

    cfg = {
        "media": {
            "background_audio": True,
            "pip": True,
            "remote_playback": ["airplay", "cast"],
            "cast_receiver_app_id": "9F8B7C6D",
        }
    }

    # 1. Cast listed in config, but bundle does NOT use remote_playback:
    #    background audio + PiP are staged, Cast module and permissions are NOT.
    scaffolder.stage_android_media(android, cfg, remote_playback_used=False)
    scaffolder.stage_ios_media(ios, cfg, remote_playback_used=False)

    staged_manifest = self._read(manifest)
    self.assertIn("android.permission.FOREGROUND_SERVICE", staged_manifest)
    self.assertIn(
        "android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK", staged_manifest
    )
    self.assertIn("android.permission.POST_NOTIFICATIONS", staged_manifest)
    self.assertIn(
        "com.google.aetherux.render.MediaPlaybackService", staged_manifest
    )
    self.assertIn('android:supportsPictureInPicture="true"', staged_manifest)
    self.assertNotIn("CastOptionsProvider", staged_manifest)
    self.assertFalse(
        os.path.exists(
            os.path.join(
                android,
                "app",
                "src",
                "main",
                "java",
                "com",
                "google",
                "aetherux",
                "cast",
                "MediaCast.kt",
            )
        )
    )
    self.assertNotIn("play-services-cast-framework", self._read(gradle))

    staged_plist = self._read(plist)
    self.assertIn("<key>UIBackgroundModes</key>", staged_plist)
    self.assertIn("<string>audio</string>", staged_plist)
    self.assertNotIn("NSLocalNetworkUsageDescription", staged_plist)
    self.assertFalse(
        os.path.exists(os.path.join(ios, "Sources", "Cast", "MediaCast.swift"))
    )

    # 2. Bundle sets remote_playback_used=True: Cast module, manifest metadata,
    #    Gradle deps, and iOS Bonjour/LocalNetwork keys are staged idempotently.
    for _ in range(2):
      scaffolder.stage_android_media(android, cfg, remote_playback_used=True)
      scaffolder.stage_ios_media(ios, cfg, remote_playback_used=True)

    staged_manifest = self._read(manifest)
    self.assertEqual(
        staged_manifest.count("com.google.aetherux.cast.CastOptionsProvider"),
        1,
    )
    self.assertIn('android:value="9F8B7C6D"', staged_manifest)
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                android,
                "app",
                "src",
                "main",
                "java",
                "com",
                "google",
                "aetherux",
                "cast",
                "MediaCast.kt",
            )
        )
    )
    gradle_text = self._read(gradle)
    self.assertEqual(
        gradle_text.count("play-services-cast-framework:21.5.0"), 1
    )
    self.assertEqual(
        gradle_text.count("androidx.mediarouter:mediarouter:1.7.0"), 1
    )

    staged_plist = self._read(plist)
    self.assertEqual(staged_plist.count("<key>UIBackgroundModes</key>"), 1)
    self.assertEqual(
        staged_plist.count("<key>NSLocalNetworkUsageDescription</key>"), 1
    )
    self.assertIn("<string>_9F8B7C6D._googlecast._tcp</string>", staged_plist)
    self.assertTrue(
        os.path.isfile(os.path.join(ios, "Sources", "Cast", "MediaCast.swift"))
    )

    # 3. _bundle_uses_remote_playback reads bundle.web.latest.json.
    self.assertFalse(scaffolder._bundle_uses_remote_playback(self.app))
    bundle_json = os.path.join(
        self.app, "dist", "_aether", "bundles", "bundle.web.latest.json"
    )
    _write(
        bundle_json,
        json.dumps({"app_policy": {"media": {"remote_playback_used": True}}}),
    )
    self.assertTrue(scaffolder._bundle_uses_remote_playback(self.app))

    # 4. Removing media (or switching to dev_host) strips all staged media claims.
    scaffolder.stage_android_media(android, {}, remote_playback_used=True)
    scaffolder.stage_ios_media(ios, {}, remote_playback_used=True)
    self.assertEqual(self._read(manifest), template_manifest)
    self.assertEqual(self._read(plist), template_plist)
    self.assertEqual(self._read(gradle), "// base\n")
    self.assertFalse(
        os.path.exists(
            os.path.join(
                android,
                "app",
                "src",
                "main",
                "java",
                "com",
                "google",
                "aetherux",
                "cast",
            )
        )
    )
    self.assertFalse(os.path.exists(os.path.join(ios, "Sources", "Cast")))

  def test_android_app_functions_staging_is_opt_in_and_idempotent(self):
    android, _, manifest = self._stage_templates()
    gradle = os.path.join(android, "app", "native_views.gradle.kts")
    _write(gradle, "// base\n")
    dist = os.path.join(self.tmp, "dist_agent_tools")
    _write(
        os.path.join(dist, "_aether", "agent_tools.json"),
        json.dumps({
            "version": 1,
            "tools": [{
                "name": "search_flights",
                "wireName": "search_flights",
                "title": "Search flights",
                "description": "Search for flights.",
                "parameters": [{
                    "name": "origin",
                    "wireName": "origin",
                    "description": "Departure airport",
                    "type": "string",
                    "required": True,
                }],
                "executionScope": "foreground",
            }],
        }),
    )
    gen = os.path.join(
        android,
        "app",
        "src",
        "main",
        "java",
        "com",
        "google",
        "aetherux",
        "generated",
        "AetherAppFunctions.kt",
    )
    # Not opted in: nothing is staged.
    self.assertEqual(
        scaffolder.stage_android_app_functions(android, dist, {}), []
    )
    self.assertFalse(os.path.exists(gen))
    self.assertNotIn("aether:app-functions", self._read(manifest))

    cfg = {"agent_tools": {"android_app_functions": True}}
    for _ in range(2):
      staged = scaffolder.stage_android_app_functions(android, dist, cfg)
    self.assertEqual([t["wireName"] for t in staged], ["search_flights"])
    self.assertIn("suspend fun search_flights(", self._read(gen))
    staged_manifest = self._read(manifest)
    self.assertEqual(staged_manifest.count("AetherAppFunctionService"), 1)
    self.assertEqual(staged_manifest.count("AetherAppFunctionsInitializer"), 1)
    self.assertIn(
        "android.permission.BIND_APP_FUNCTION_SERVICE", staged_manifest
    )
    self.assertEqual(
        self._read(gradle).count("androidx.appfunctions:appfunctions:"), 1
    )

    # Opting out (or a build without tools) removes every trace.
    scaffolder.stage_android_app_functions(android, dist, {})
    self.assertFalse(os.path.exists(gen))
    self.assertNotIn("aether:app-functions", self._read(manifest))
    self.assertNotIn("appfunctions", self._read(gradle))

  def test_ios_app_intents_staging(self):
    _, ios, _ = self._stage_templates()
    dist = os.path.join(self.tmp, "dist_intents")
    path = os.path.join(ios, scaffolder.IOS_APP_INTENTS_FILE)
    self.assertEqual(scaffolder.stage_ios_app_intents(ios, dist), [])
    self.assertFalse(os.path.exists(path))
    _write(
        os.path.join(dist, "_aether", "agent_tools.json"),
        json.dumps({
            "version": 1,
            "tools": [{
                "name": "clear",
                "wireName": "clear",
                "description": "Clear the search.",
                "parameters": [],
                "executionScope": "foreground",
            }],
        }),
    )
    for _ in range(2):
      staged = scaffolder.stage_ios_app_intents(ios, dist)
    self.assertEqual([t["wireName"] for t in staged], ["clear"])
    src = self._read(path)
    self.assertIn("struct ClearIntent: AppIntent {", src)
    self.assertIn('Intents.shared.invoke(\n      tool: "clear"', src)
    os.remove(os.path.join(dist, "_aether", "agent_tools.json"))
    scaffolder.stage_ios_app_intents(ios, dist)
    self.assertFalse(os.path.exists(path))

  def test_notifications_staging_android_ios_and_web(self):
    android, ios, manifest = self._stage_templates()
    gradle = os.path.join(android, "app", "native_views.gradle.kts")
    _write(gradle, "// base\n")
    template_manifest = self._read(manifest)
    entitlements = os.path.join(ios, scaffolder.IOS_ENTITLEMENTS_FILE)

    # 1. Shorthand `"notifications": True` stages POST_NOTIFICATIONS, default
    #    channel metadata, FCM service + PushFcm.kt + firebase-messaging
    #    dependency, and iOS aps-environment.
    cfg_shorthand = {"notifications": True}
    for _ in range(2):
      scaffolder.stage_android_notifications(android, cfg_shorthand)
      scaffolder.stage_ios_notifications(ios, cfg_shorthand)

    staged_manifest = self._read(manifest)
    self.assertEqual(
        staged_manifest.count("android.permission.POST_NOTIFICATIONS"), 1
    )
    self.assertEqual(
        staged_manifest.count(
            "com.google.aetherux.notifications.DEFAULT_CHANNEL_ID"
        ),
        1,
    )
    self.assertIn('android:value="aether_default"', staged_manifest)
    self.assertEqual(
        staged_manifest.count(
            "com.google.aetherux.push.fcm.FcmMessagingService"
        ),
        1,
    )
    fcm_kt = os.path.join(
        android,
        "app",
        "src",
        "main",
        "java",
        "com",
        "google",
        "aetherux",
        "push",
        "fcm",
        "PushFcm.kt",
    )
    self.assertTrue(os.path.isfile(fcm_kt))
    gradle_text = self._read(gradle)
    self.assertEqual(gradle_text.count("firebase-messaging:24.0.0"), 1)
    self.assertTrue(os.path.isfile(entitlements))
    self.assertIn("<key>aps-environment</key>", self._read(entitlements))

    # 2. Custom channel + non-FCM transport omits FCM service and Firebase
    #    Gradle dependency.
    cfg_custom = {
        "notifications": {
            "enabled": True,
            "android": {
                "transport": "custom_push",
                "channels": [{"id": "uploads", "name": "New Uploads"}],
            },
        }
    }
    scaffolder.stage_android_notifications(android, cfg_custom)
    staged_custom = self._read(manifest)
    self.assertIn('android:value="uploads"', staged_custom)
    self.assertNotIn("FcmMessagingService", staged_custom)
    self.assertFalse(os.path.exists(fcm_kt))
    self.assertNotIn("firebase-messaging", self._read(gradle))

    # 3. Web service worker staging (`dist/_aether/sw.js`) when notifications
    #    enabled vs disabled.
    fake_sw = os.path.join(
        self.tmp, "client", "web", "runtime", "dist", "sw.js"
    )
    _write(fake_sw, "// service worker\n")
    self.quietly(
        build_app.sync_app_service_worker,
        self.tmp,
        self.app,
        "dist",
        cfg_shorthand,
    )
    staged_sw = os.path.join(self.app, "dist", "_aether", "sw.js")
    self.assertTrue(os.path.isfile(staged_sw))
    self.quietly(
        build_app.sync_app_service_worker,
        self.tmp,
        self.app,
        "dist",
        {"notifications": False},
    )
    self.assertFalse(os.path.exists(staged_sw))

    # 4. Disabling notifications (or switching to dev_host) removes all staged
    #    claims.
    scaffolder.stage_android_notifications(android, {})
    scaffolder.stage_ios_notifications(ios, {})
    self.assertEqual(self._read(manifest), template_manifest)
    self.assertEqual(self._read(gradle), "// base\n")
    self.assertFalse(os.path.exists(entitlements))

  def test_host_functions_are_staged(self):
    host = os.path.join(self.app, "src", "host_functions")
    android_src = (
        "package com.google.aetherux.app.host\n\nobject AppHostFunctions {\n"
        "  fun registerAll(app: android.content.Context) { /* acme */ }\n}\n"
    )
    ios_src = (
        "enum AppHostFunctions {\n"
        "  static func registerAll() { /* acme */ }\n}\n"
    )
    _write(os.path.join(host, "android.kt"), android_src)
    _write(os.path.join(host, "ios.swift"), ios_src)
    self.assertEqual(self._staged_host_functions(), (android_src, ios_src))

  def test_host_functions_default_when_missing(self):
    # A stale copy from an earlier build, of a file the app has since deleted.
    _write(
        os.path.join(
            self.tmp,
            "android",
            "app",
            "src",
            "main",
            "java",
            "com",
            "google",
            "aetherux",
            "app",
            "host",
            "Stale.kt",
        ),
        "stale",
    )
    kt, swift = self._staged_host_functions()
    self.assertEqual(
        kt, scaffolder.native_view_packages.kotlin_default_host_functions()
    )
    self.assertIn("package com.google.aetherux.app.host\n", kt)
    self.assertIn(
        "object AppHostFunctions {\n"
        "  fun registerAll(app: android.content.Context) {}\n}",
        kt,
    )
    self.assertIn(
        "enum AppHostFunctions {\n  static func registerAll() {}\n}", swift
    )
    self.assertFalse(
        os.path.exists(
            os.path.join(
                self.tmp,
                "android",
                "app",
                "src",
                "main",
                "java",
                "com",
                "google",
                "aetherux",
                "app",
                "host",
                "Stale.kt",
            )
        )
    )

  def test_host_functions_multi_file_modes_and_macos_fallback(self):
    host = os.path.join(self.app, "src", "host_functions")
    android = os.path.join(self.tmp, "android")
    ios = os.path.join(self.tmp, "ios")
    macos = os.path.join(self.tmp, "macos")
    a_host = os.path.join(
        android,
        "app",
        "src",
        "main",
        "java",
        "com",
        "google",
        "aetherux",
        "app",
        "host",
    )
    i_host = os.path.join(ios, "Sources", "Host")
    m_host = os.path.join(macos, "Sources", "Host")

    # 1. File + companion directory + nested subdir + ignored non-matching file.
    _write(os.path.join(host, "android.kt"), "// entry kt\n")
    _write(os.path.join(host, "android", "Helpers.kt"), "// helper kt\n")
    _write(os.path.join(host, "android", "sub", "Deep.kt"), "// deep kt\n")
    _write(os.path.join(host, "android", "README.md"), "ignore me\n")
    _write(os.path.join(host, "ios.swift"), "// entry swift\n")
    _write(os.path.join(host, "ios", "Helpers.swift"), "// helper swift\n")
    _write(os.path.join(host, "ios", "Sub", "Deep.swift"), "// deep swift\n")
    _write(os.path.join(host, "ios", ".DS_Store"), "ignore me\n")

    # Stale nested file from an earlier build should be removed.
    _write(os.path.join(a_host, "old", "Stale.kt"), "// stale\n")

    self.quietly(scaffolder.stage_host_functions, self.app, android, "android")
    self.quietly(scaffolder.stage_host_functions, self.app, ios, "ios")
    self.quietly(scaffolder.stage_host_functions, self.app, macos, "macos")

    self.assertEqual(self._read(os.path.join(a_host, "AppHostFunctions.kt")), "// entry kt\n")
    self.assertEqual(self._read(os.path.join(a_host, "Helpers.kt")), "// helper kt\n")
    self.assertEqual(self._read(os.path.join(a_host, "sub", "Deep.kt")), "// deep kt\n")
    self.assertFalse(os.path.exists(os.path.join(a_host, "README.md")))
    self.assertFalse(os.path.exists(os.path.join(a_host, "old", "Stale.kt")))

    self.assertEqual(self._read(os.path.join(i_host, "AppHostFunctions.swift")), "// entry swift\n")
    self.assertEqual(self._read(os.path.join(i_host, "Helpers.swift")), "// helper swift\n")
    self.assertEqual(self._read(os.path.join(i_host, "Sub", "Deep.swift")), "// deep swift\n")
    self.assertFalse(os.path.exists(os.path.join(i_host, ".DS_Store")))

    # macOS falls back to ios.swift + ios/ when neither macos.swift nor macos/ exists.
    self.assertEqual(self._read(os.path.join(m_host, "AppHostFunctions.swift")), "// entry swift\n")
    self.assertEqual(self._read(os.path.join(m_host, "Helpers.swift")), "// helper swift\n")
    self.assertEqual(self._read(os.path.join(m_host, "Sub", "Deep.swift")), "// deep swift\n")

    # Generated Xcode project includes all staged Swift files under Sources/Host/.
    pbxproj_path = scaffolder.stage_ios_xcodeproj(
        ios, self.config, "DemoApp", packages=[], scripting_enabled=True
    )
    pbxproj = self._read(pbxproj_path)
    self.assertIn('path = "Sources/Host/AppHostFunctions.swift"', pbxproj)
    self.assertIn('path = "Sources/Host/Helpers.swift"', pbxproj)
    self.assertIn('path = "Sources/Host/Sub/Deep.swift"', pbxproj)

    # 2. Empty macos/ (only non-matching file) still falls back to ios.
    _write(os.path.join(host, "macos", "README.md"), "empty\n")
    self.quietly(scaffolder.stage_host_functions, self.app, macos, "macos")
    self.assertEqual(self._read(os.path.join(m_host, "Helpers.swift")), "// helper swift\n")

    # 3. macos/ with a .swift file overrides ios as a unit (does NOT mix ios.swift/ios/).
    _write(os.path.join(host, "macos", "MacHost.swift"), "// mac dir\n")
    self.quietly(scaffolder.stage_host_functions, self.app, macos, "macos")
    self.assertEqual(self._read(os.path.join(m_host, "MacHost.swift")), "// mac dir\n")
    self.assertFalse(os.path.exists(os.path.join(m_host, "AppHostFunctions.swift")))
    self.assertFalse(os.path.exists(os.path.join(m_host, "Helpers.swift")))

    # 4. macos.swift alone also overrides ios as a unit.
    shutil.rmtree(os.path.join(host, "macos"))
    _write(os.path.join(host, "macos.swift"), "// mac file\n")
    self.quietly(scaffolder.stage_host_functions, self.app, macos, "macos")
    self.assertEqual(self._read(os.path.join(m_host, "AppHostFunctions.swift")), "// mac file\n")
    self.assertFalse(os.path.exists(os.path.join(m_host, "Helpers.swift")))

    # 5. Directory-only mode for Android and iOS (no synthetic default emitted).
    os.remove(os.path.join(host, "android.kt"))
    _write(os.path.join(host, "android", "AppHostFunctions.kt"), "// dir entry kt\n")
    os.remove(os.path.join(host, "ios.swift"))
    self.quietly(scaffolder.stage_host_functions, self.app, android, "android")
    self.quietly(scaffolder.stage_host_functions, self.app, ios, "ios")
    self.assertEqual(self._read(os.path.join(a_host, "AppHostFunctions.kt")), "// dir entry kt\n")
    self.assertFalse(os.path.exists(os.path.join(i_host, "AppHostFunctions.swift")))
    self.assertEqual(self._read(os.path.join(i_host, "Helpers.swift")), "// helper swift\n")

    # 6. Directory with only non-matching files writes the default stub.
    shutil.rmtree(os.path.join(host, "android"))
    _write(os.path.join(host, "android", "README.md"), "no kt here\n")
    self.quietly(scaffolder.stage_host_functions, self.app, android, "android")
    self.assertEqual(
        self._read(os.path.join(a_host, "AppHostFunctions.kt")),
        scaffolder.native_view_packages.kotlin_default_host_functions(),
    )

  def test_host_functions_rejects_collisions_and_symlink_escapes(self):
    host = os.path.join(self.app, "src", "host_functions")
    android = os.path.join(self.tmp, "android")
    ios = os.path.join(self.tmp, "ios")

    # Exact collision: android.kt + android/AppHostFunctions.kt.
    _write(os.path.join(host, "android.kt"), "// entry\n")
    _write(os.path.join(host, "android", "AppHostFunctions.kt"), "// dup\n")
    with self.assertRaisesRegex(ValueError, "collision"):
      scaffolder.stage_host_functions(self.app, android, "android")

    # Case-insensitive collision: ios.swift + ios/apphostfunctions.swift.
    _write(os.path.join(host, "ios.swift"), "// entry\n")
    _write(os.path.join(host, "ios", "apphostfunctions.swift"), "// dup\n")
    with self.assertRaisesRegex(ValueError, "collision"):
      scaffolder.stage_host_functions(self.app, ios, "ios")

    # Symlink file escaping src/host_functions/.
    shutil.rmtree(host)
    outside = os.path.join(self.app, "src", "secret.kt")
    _write(outside, "// secret\n")
    os.makedirs(os.path.join(host, "android"), exist_ok=True)
    os.symlink(outside, os.path.join(host, "android", "Escape.kt"))
    with self.assertRaisesRegex(ValueError, "escapes"):
      scaffolder.stage_host_functions(self.app, android, "android")

    # Symlink directory escaping src/host_functions/.
    os.unlink(os.path.join(host, "android", "Escape.kt"))
    outside_dir = os.path.join(self.app, "outside_dir")
    _write(os.path.join(outside_dir, "Leak.kt"), "// leak\n")
    os.symlink(outside_dir, os.path.join(host, "android", "sub"))
    with self.assertRaisesRegex(ValueError, "escapes"):
      scaffolder.stage_host_functions(self.app, android, "android")

    # Single-file entry symlink escaping src/host_functions/.
    shutil.rmtree(host)
    os.makedirs(host, exist_ok=True)
    os.symlink(outside, os.path.join(host, "android.kt"))
    with self.assertRaisesRegex(ValueError, "escapes"):
      scaffolder.stage_host_functions(self.app, android, "android")

    # src/host_functions itself escaping src/.
    shutil.rmtree(host)
    os.symlink(outside_dir, host)
    with self.assertRaisesRegex(ValueError, "escapes"):
      scaffolder.stage_host_functions(self.app, android, "android")

    # Validation happens before wiping existing staged host_dir.
    os.unlink(host)
    a_host = os.path.join(
        android, "app", "src", "main", "java", "com", "google", "aetherux", "app", "host"
    )
    sentinel = os.path.join(a_host, "Existing.kt")
    _write(sentinel, "// keep me\n")
    _write(os.path.join(host, "android.kt"), "// entry\n")
    _write(os.path.join(host, "android", "AppHostFunctions.kt"), "// dup\n")
    with self.assertRaisesRegex(ValueError, "collision"):
      scaffolder.stage_host_functions(self.app, android, "android")
    self.assertTrue(os.path.isfile(sentinel))

    # Cyclic directory symlink is rejected.
    shutil.rmtree(host)
    os.makedirs(os.path.join(host, "android"), exist_ok=True)
    os.symlink(os.path.join(host, "android"), os.path.join(host, "android", "loop"))
    with self.assertRaisesRegex(ValueError, "cyclic"):
      scaffolder.stage_host_functions(self.app, android, "android")

    # Broken macos.swift symlink rejects instead of falling back to ios.swift.
    shutil.rmtree(host)
    macos = os.path.join(self.tmp, "macos")
    _write(os.path.join(host, "ios.swift"), "// ios fallback\n")
    os.symlink(os.path.join(host, "missing.swift"), os.path.join(host, "macos.swift"))
    with self.assertRaisesRegex(ValueError, "broken or non-file symlink"):
      scaffolder.stage_host_functions(self.app, macos, "macos")

    # Duplicate Swift basenames across nested iOS subdirs are rejected.
    shutil.rmtree(host)
    _write(os.path.join(host, "ios", "SubA", "Helper.swift"), "// a\n")
    _write(os.path.join(host, "ios", "SubB", "helper.swift"), "// b\n")
    with self.assertRaisesRegex(ValueError, "duplicate basename"):
      scaffolder.stage_host_functions(self.app, ios, "ios")

    # Nested AppHostFunctions.swift colliding with ios.swift is rejected.
    shutil.rmtree(host)
    _write(os.path.join(host, "ios.swift"), "// entry\n")
    _write(os.path.join(host, "ios", "Sub", "AppHostFunctions.swift"), "// dup\n")
    with self.assertRaisesRegex(ValueError, "duplicate basename"):
      scaffolder.stage_host_functions(self.app, ios, "ios")

    # Reserved Apple harness filename is rejected.
    shutil.rmtree(host)
    _write(os.path.join(host, "ios", "Sub", "ContentView.swift"), "// reserved\n")
    with self.assertRaisesRegex(ValueError, "reserved Apple harness filename"):
      scaffolder.stage_host_functions(self.app, ios, "ios")

    # Android still allows matching basenames in distinct subdirectories.
    shutil.rmtree(host)
    _write(os.path.join(host, "android", "a", "Helper.kt"), "package x.a\n")
    _write(os.path.join(host, "android", "b", "Helper.kt"), "package x.b\n")
    self.quietly(scaffolder.stage_host_functions, self.app, android, "android")
    self.assertTrue(os.path.isfile(os.path.join(a_host, "a", "Helper.kt")))
    self.assertTrue(os.path.isfile(os.path.join(a_host, "b", "Helper.kt")))

  def test_network_config_carries_client_version(self):
    android = os.path.join(self.tmp, "android")
    scaffolder.stage_network_config(self.app, self.tmp, android, self.config)
    with open(
        os.path.join(
            android,
            "app",
            "src",
            "main",
            "assets",
            "aether_network_config.json",
        )
    ) as f:
      self.assertEqual(json.load(f)["client_version"], "v4")
    ios = os.path.join(self.tmp, "ios")
    scaffolder.stage_ios_network_config(self.app, self.tmp, ios, self.config)
    with open(
        os.path.join(ios, "Resources", "aether_network_config.json")
    ) as f:
      self.assertEqual(json.load(f)["client_version"], "v4")

  def test_web_staging(self):
    ok, _ = self.quietly(
        build_app.sync_native_views,
        self.tmp,
        self.app,
        "dist",
        None,
        self.config,
    )
    self.assertTrue(ok)
    dist = os.path.join(self.app, "dist", "native_views")
    self.assertTrue(os.path.exists(os.path.join(dist, "MapView", "web.html")))
    self.assertTrue(os.path.exists(os.path.join(dist, "MapView", "web.css")))
    self.assertTrue(os.path.exists(os.path.join(dist, "Card", "web.html")))
    with open(os.path.join(dist, "native_views.json")) as f:
      self.assertEqual(
          json.load(f)["packages"],
          {"local/Card": "1.0.0", "local/MapView": "1.0.0"},
      )
    app_dts_path = os.path.join(self.app, "dist", "aether_app.d.ts")
    self.assertTrue(os.path.isfile(app_dts_path))
    with open(app_dts_path) as f:
      app_dts = f.read()
    self.assertIn("export interface BoxProps", app_dts)
    self.assertIn("export const Aether: AetherGlobal;", app_dts)
    self.assertIn("export interface MapViewProps {", app_dts)
    self.assertIn("export interface CardProps {", app_dts)
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                self.app, "src", "native_views", "MapView", "index.d.ts"
            )
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(self.app, "src", "native_views", "Card", "index.d.ts")
        )
    )

  def test_web_vendor_files_are_staged(self):
    pkg = os.path.join(self.app, "src", "native_views", "Player")
    _write(
        os.path.join(pkg, "aether_native_view.json"),
        json.dumps({
            "name": "local/Player",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Player",
            "web": {
                "entry": "web/web.html",
                "assets": ["web/player.mjs"],
                "vendor": {
                    "web/vendor/engine.js": ["${PLAYER_ENGINE_FOR_TEST}"]
                },
            },
        }),
    )
    _write(os.path.join(pkg, "web", "web.html"), "<x-player></x-player>")
    _write(os.path.join(pkg, "web", "player.mjs"), "export {};")
    engine = os.path.join(self.tmp, "engine.js")
    _write(engine, "engine")
    os.environ["PLAYER_ENGINE_FOR_TEST"] = engine
    self.addCleanup(os.environ.pop, "PLAYER_ENGINE_FOR_TEST", None)
    ok, _ = self.quietly(
        build_app.sync_native_views,
        self.tmp,
        self.app,
        "dist",
        None,
        self.config,
    )
    self.assertTrue(ok)
    dist = os.path.join(self.app, "dist", "native_views", "Player")
    self.assertTrue(os.path.exists(os.path.join(dist, "web.html")))
    self.assertTrue(os.path.exists(os.path.join(dist, "web", "player.mjs")))
    with open(os.path.join(dist, "web", "vendor", "engine.js")) as f:
      self.assertEqual(f.read(), "engine")

  def test_client_version_mismatch_stops_the_build(self):
    self.quietly(scaffolder.resolve_native_view_packages, self.app, self.config)
    shutil.rmtree(os.path.join(self.app, "src", "native_views", "Card"))
    packages, out = self.quietly(
        scaffolder.resolve_native_view_packages, self.app, self.config
    )
    self.assertIsNone(packages)
    self.assertIn("don't match client_versions.json", out)
    self.assertIn("removed  local/Card", out)
    ok, out = self.quietly(
        build_app.sync_native_views,
        self.tmp,
        self.app,
        "dist",
        None,
        self.config,
    )
    self.assertFalse(ok)
    self.assertIn('Set "client_version": "v5"', out)

  def test_android_core_library_follows_scripting(self):
    out_root = os.path.join(self.tmp, "out")
    core_dir = os.path.join(out_root, "client", "core", "android")
    _write(os.path.join(core_dir, "libaether_client_core_shared.so"), "full")
    _write(os.path.join(core_dir, "libaether_client_core_shared_lean.so"), "lean")
    android = os.path.join(self.tmp, "android")
    abi_dir = os.path.join(android, "app", "src", "main", "jniLibs", "arm64-v8a")

    staged, _ = self.quietly(
        scaffolder.stage_android_core_library, android, out_root, False
    )
    self.assertTrue(staged)
    self.assertEqual(
        os.listdir(abi_dir), ["libaether_client_core_shared_lean.so"]
    )

    # Re-enabling scripting swaps in the full library and drops the lean one.
    staged, _ = self.quietly(
        scaffolder.stage_android_core_library, android, out_root, True
    )
    self.assertTrue(staged)
    self.assertEqual(os.listdir(abi_dir), ["libaether_client_core_shared.so"])

    # A library that was not built stages nothing, not a stale variant.
    os.remove(os.path.join(core_dir, "libaether_client_core_shared_lean.so"))
    staged, out = self.quietly(
        scaffolder.stage_android_core_library, android, out_root, False
    )
    self.assertFalse(staged)
    self.assertEqual(os.listdir(abi_dir), [])
    self.assertIn("not built", out)

  def test_ios_core_library_follows_scripting(self):
    out_root = os.path.join(self.tmp, "out_ios")
    core_dir = os.path.join(out_root, "client", "core", "ios")
    _write(os.path.join(core_dir, "libaether_client_core_shared.a"), "full")
    _write(
        os.path.join(core_dir, "libaether_client_core_shared_lean.a"), "lean"
    )
    ios = os.path.join(self.tmp, "ios")
    frameworks_dir = os.path.join(ios, "Frameworks")

    staged, _ = self.quietly(
        scaffolder.stage_ios_core_library, ios, out_root, False
    )
    self.assertTrue(staged)
    self.assertEqual(
        os.listdir(frameworks_dir), ["libaether_client_core_shared_lean.a"]
    )

    # Re-enabling scripting swaps in the full library and drops the lean one.
    staged, _ = self.quietly(
        scaffolder.stage_ios_core_library, ios, out_root, True
    )
    self.assertTrue(staged)
    self.assertEqual(
        os.listdir(frameworks_dir), ["libaether_client_core_shared.a"]
    )

    # A library that was not built stages nothing, not a stale variant.
    os.remove(os.path.join(core_dir, "libaether_client_core_shared_lean.a"))
    staged, out = self.quietly(
        scaffolder.stage_ios_core_library, ios, out_root, False
    )
    self.assertFalse(staged)
    self.assertEqual(os.listdir(frameworks_dir), [])
    self.assertIn("not built", out)

  def test_scripting_setting_matches_the_server(self):
    enabled = scaffolder.build_common.scripting_setting_enabled
    for value in (True, "enabled", "on", "yes", "", None):
      self.assertTrue(enabled(value), value)
    for value in (False, "disabled", "DISABLED", " off ", "false", "no"):
      self.assertFalse(enabled(value), value)

  def test_prebuild_refreshes_templates_even_when_dest_mtime_is_newer(self):
    _write(
        os.path.join(self.app, "aether_app_config.json"),
        json.dumps(
            {"name": "TestApp", "app_kind": "dev_host", "client_version": "v4"}
        ),
    )
    out_root = os.path.join(self.tmp, "out_prebuild")
    os.environ["AETHER_OUT_ROOT"] = out_root
    self.addCleanup(os.environ.pop, "AETHER_OUT_ROOT", None)

    ok, _ = self.quietly(scaffolder.prebuild_app, self.app, False)
    self.assertTrue(ok)

    staged_manifest = os.path.join(
        out_root,
        "apps",
        "app",
        "android",
        "app",
        "src",
        "main",
        "AndroidManifest.xml",
    )
    self.assertTrue(os.path.exists(staged_manifest))
    self.assertIn("com.google.android.geo.API_KEY", self._read(staged_manifest))

    # Simulate an older staged manifest whose mtime was bumped after the template's mtime
    # (for example, by a previous local prebuild before `rsync -a` synced a newer template
    # with an earlier remote timestamp).
    _write(
        staged_manifest,
        "<manifest><application><activity"
        ' android:name=".MainActivity"><intent-filter><category'
        ' android:name="android.intent.category.LAUNCHER"'
        " /></intent-filter></activity></application></manifest>",
    )
    future_mtime = os.path.getmtime(staged_manifest) + 3600.0
    os.utime(staged_manifest, (future_mtime, future_mtime))

    ok, _ = self.quietly(scaffolder.prebuild_app, self.app, False)
    self.assertTrue(ok)
    refreshed = self._read(staged_manifest)
    self.assertIn("com.google.android.geo.API_KEY", refreshed)
    self.assertIn('android:value="${MAPS_API_KEY}"', refreshed)

  def test_flutter_scaffold_and_prebuild_quarantines_mobile_harnesses(self):
    out_root = os.path.join(self.tmp, "out_flutter")
    os.environ["AETHER_OUT_ROOT"] = out_root
    self.addCleanup(os.environ.pop, "AETHER_OUT_ROOT", None)

    flutter_app = os.path.join(self.tmp, "flutter_app")
    ok, _ = self.quietly(
        lambda: scaffolder.scaffold_app(
            flutter_app,
            custom_name="FlutterDemo",
            force=False,
            template="blank",
            dialect="jsx",
            platform="flutter",
        )
    )
    self.assertTrue(ok)
    cfg = json.loads(
        self._read(os.path.join(flutter_app, "aether_app_config.json"))
    )
    self.assertEqual(cfg["platforms"], ["flutter", "web"])

    # Add a local Flutter native view, host function, and compiled dist/ assets.
    # Bump client_version from v1 to v2 since local/Badge was added post-init.
    cfg["client_version"] = "v2"
    cfg["native_views"] = {"local/Badge": {"path": "src/native_views/Badge"}}
    _write(
        os.path.join(flutter_app, "aether_app_config.json"),
        json.dumps(cfg, indent=2),
    )
    _write(
        os.path.join(
            flutter_app, "src", "native_views", "Badge", "flutter.dart"
        ),
        "import 'package:aether_flutter/aether_flutter.dart';\n"
        "void registerBadge(NativeViewRegistry r) {}\n",
    )
    _write(
        os.path.join(flutter_app, "src", "host_functions", "flutter.dart"),
        "import 'package:aether_flutter/aether_flutter.dart';\n"
        "class AppHostFunctions {\n"
        "  static void registerAll(HostFunctionRegistry r) {}\n"
        "}\n",
    )
    _write(os.path.join(flutter_app, "dist", "index.pb"), "pb")
    _write(
        os.path.join(
            flutter_app, "dist", "_aether", "bundles", "aether_seed.flutter.pb"
        ),
        "seed",
    )

    ok, _ = self.quietly(scaffolder.prebuild_app, flutter_app, False)
    self.assertTrue(ok)

    staged_root = os.path.join(out_root, "apps", "flutter_app")
    self.assertTrue(
        os.path.isfile(os.path.join(staged_root, "flutter", "pubspec.yaml"))
    )
    self.assertFalse(os.path.exists(os.path.join(staged_root, "android")))
    self.assertFalse(os.path.exists(os.path.join(staged_root, "ios")))
    registry = self._read(
        os.path.join(
            staged_root,
            "flutter",
            "lib",
            "native",
            "native_views_registry.dart",
        )
    )
    self.assertIn("registerBadge(registry);", registry)
    # Verify dist/ holds purely server/CDN assets (no .dart or pubspec.yaml).
    for root, _, files in os.walk(os.path.join(flutter_app, "dist")):
      for fname in files:
        self.assertFalse(fname.endswith(".dart"), os.path.join(root, fname))
        self.assertNotEqual(fname, "pubspec.yaml")

  def test_macos_prebuild_is_opt_in_and_stages_harness_and_assets(self):
    out_root = os.path.join(self.tmp, "out_macos")
    os.environ["AETHER_OUT_ROOT"] = out_root
    self.addCleanup(os.environ.pop, "AETHER_OUT_ROOT", None)

    core_dir = os.path.join(out_root, "client", "core", "macos")
    _write(os.path.join(core_dir, "libaether_client_core_shared.a"), "macos-a")

    app_dir = os.path.join(self.tmp, "desktop_app")
    _write(
        os.path.join(app_dir, "aether_app_config.json"),
        json.dumps({"name": "DesktopApp", "client_version": "v1"}),
    )
    _write(
        os.path.join(
            app_dir, "dist", "_aether", "bundles", "aether_seed.macos.pb"
        ),
        "macos-seed",
    )
    _write(
        os.path.join(
            app_dir, "dist", "_aether", "bundles", "bundle.macos.latest.pb"
        ),
        "macos-bundle",
    )

    # 1. Default platforms (android, ios, web) do NOT stage macos/.
    ok, _ = self.quietly(scaffolder.prebuild_app, app_dir, False)
    self.assertTrue(ok)
    staged_root = os.path.join(out_root, "apps", "desktop_app")
    self.assertFalse(os.path.exists(os.path.join(staged_root, "macos")))

    # 2. Opting in via `"platforms": [..., "macos"]` stages macos/.
    _write(
        os.path.join(app_dir, "aether_app_config.json"),
        json.dumps({
            "name": "DesktopApp",
            "platforms": ["android", "ios", "macos", "web"],
            "client_version": "v1",
        }),
    )
    ok, _ = self.quietly(scaffolder.prebuild_app, app_dir, False)
    self.assertTrue(ok)
    dest_macos = os.path.join(staged_root, "macos")
    self.assertTrue(os.path.isdir(dest_macos))
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                dest_macos, "Frameworks", "libaether_client_core_shared.a"
            )
        )
    )
    self.assertTrue(
        os.path.isfile(os.path.join(dest_macos, "Resources", "aether_seed.pb"))
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(dest_macos, "Resources", "aether", "seed.pb")
        )
    )
    self.assertTrue(
        os.path.isfile(os.path.join(dest_macos, "Resources", "main.pb"))
    )
    self.assertTrue(os.path.isfile(os.path.join(dest_macos, "Package.swift")))
    self.assertIn(
        "<key>LSMinimumSystemVersion</key>",
        self._read(os.path.join(dest_macos, "Info.plist")),
    )

  def test_ios_mobile_assets_stage_bundle_seed_and_images(self):
    dist_dir = os.path.join(self.app, "dist")
    _write(
        os.path.join(dist_dir, "_aether", "bundles", "bundle.ios.latest.pb"),
        "ios-bundle-bytes",
    )
    _write(
        os.path.join(dist_dir, "_aether", "bundles", "aether_seed.ios.pb"),
        "ios-seed-bytes",
    )
    _write(
        os.path.join(dist_dir, "images", "hero.png"),
        "hero-image-bytes",
    )
    _write(
        os.path.join(dist_dir, "index.pb"),
        "index-route-bytes",
    )
    ios = os.path.join(self.tmp, "ios_assets")
    scaffolder.stage_ios_mobile_assets(self.app, ios, dist_dir)

    self.assertEqual(
        self._read(
            os.path.join(
                ios, "Resources", "_aether", "bundles", "bundle.ios.latest.pb"
            )
        ),
        "ios-bundle-bytes",
    )
    self.assertEqual(
        self._read(
            os.path.join(ios, "Resources", "_aether", "bundles", "latest.pb")
        ),
        "ios-bundle-bytes",
    )
    self.assertEqual(
        self._read(os.path.join(ios, "Resources", "main.pb")),
        "ios-bundle-bytes",
    )
    self.assertEqual(
        self._read(os.path.join(ios, "Resources", "aether_seed.pb")),
        "ios-seed-bytes",
    )
    self.assertEqual(
        self._read(os.path.join(ios, "Resources", "aether", "seed.pb")),
        "ios-seed-bytes",
    )
    self.assertEqual(
        self._read(os.path.join(ios, "Resources", "images", "hero.png")),
        "hero-image-bytes",
    )
    self.assertEqual(
        self._read(os.path.join(ios, "Resources", "index.pb")),
        "index-route-bytes",
    )

  def test_ios_and_android_bundle_id_and_build_number_overrides(self):
    _, ios, _ = self._stage_templates()
    # Default harness Info.plist uses dev.aetherux.app.
    self.assertIn(
        "<string>dev.aetherux.app</string>",
        self._read(os.path.join(ios, "Info.plist")),
    )

    scaffolder.stage_ios_app_plist(
        ios,
        {
            "version": "2.4.0",
            "ios": {
                "bundle_id": "com.example.customapp",
                "build_number": 42,
            },
        },
        "CustomApp",
    )
    with contextlib.redirect_stdout(io.StringIO()):
      scaffolder.stage_ios_open_links(ios, {"app_kind": "dev_host"})
    plist_text = self._read(os.path.join(ios, "Info.plist"))
    self.assertIn("<string>com.example.customapp</string>", plist_text)
    self.assertIn("<string>2.4.0</string>", plist_text)
    self.assertIn("<string>42</string>", plist_text)
    self.assertIn("<string>dev.aetherux.open</string>", plist_text)

    android = os.path.join(self.tmp, "android_override")
    _write(
        os.path.join(android, "app", "build.gradle.kts"),
        "android {\n    defaultConfig {\n        applicationId ="
        ' "dev.aetherux.app"\n        versionCode = 1\n       '
        ' versionName = "1.0"\n    }\n}\n',
    )
    scaffolder.stage_app_strings(
        android,
        {
            "version": "2.4.0",
            "android": {
                "application_id": "com.example.customapp",
                "version_code": 42,
            },
        },
        "CustomApp",
    )
    gradle_text = self._read(os.path.join(android, "app", "build.gradle.kts"))
    self.assertIn('applicationId = "com.example.customapp"', gradle_text)
    self.assertIn("versionCode = 42", gradle_text)
    self.assertIn('versionName = "2.4.0"', gradle_text)

  def test_apple_sdk_bindings_and_xcodeproj_staging(self):
    fake_root = os.path.join(self.tmp, "fake_project_root")
    _write(
        os.path.join(
            fake_root, "client", "ios", "swiftui", "sdk", "AetherMainView.swift"
        ),
        "import SwiftUI\npublic struct AetherMainView {}\n",
    )
    _write(
        os.path.join(fake_root, "protocol", "layout.proto"),
        'syntax = "proto3";\nmessage UINode { string id = 1; }\n',
    )
    _write(
        os.path.join(fake_root, "tools", "gen_node_accessors.py"),
        "def parse_proto(_text):\n  return ({'UINode': []}, {}, {})\n"
        "def collect(*_args):\n  return []\n"
        "def parse_proto_enums(_text):\n  return []\n"
        "def render_swift_bridge(_acc):\n  return '// bridge\\n'\n"
        "def render_swift_node(_acc, _enums):\n  return '// node\\n'\n",
    )

    out_root = os.path.join(self.tmp, "out_apple_sdk")
    core_ios_dir = os.path.join(
        out_root, "client", "core", "ios", "aether_client_swift_bindings"
    )
    _write(
        os.path.join(core_ios_dir, "aether_client_core_shared.swift"),
        "public func aetherInit() {}\n",
    )
    _write(
        os.path.join(core_ios_dir, "aether_client_core_sharedFFI.h"),
        "#pragma once\n",
    )
    _write(
        os.path.join(core_ios_dir, "aether_client_core_sharedFFI.modulemap"),
        "module aether_client_core_sharedFFI {\n    header"
        ' "aether_client_core_sharedFFI.h"\n    export *\n}\n',
    )

    _, dest_ios, _ = self._stage_templates()
    _write(
        os.path.join(dest_ios, "Sources", "AetherApp.swift"),
        "import SwiftUI\n@main struct AetherApp {}\n",
    )
    ok = scaffolder.stage_apple_sdk_and_bindings(
        fake_root,
        dest_ios,
        out_root,
        platform="ios",
        scripting_enabled=True,
    )
    self.assertTrue(ok)
    self.assertTrue(
        os.path.isfile(
            os.path.join(dest_ios, "SDK", "AetherUXSdk", "AetherMainView.swift")
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(dest_ios, "SDK", "AetherUXSdk", "UpbNode.swift")
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(dest_ios, "SDK", "AetherUXSdk", "UpbNodeBridge.swift")
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                dest_ios,
                "SDK",
                "aether_client_core_shared",
                "aether_client_core_shared.swift",
            )
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                dest_ios,
                "SDK",
                "aether_client_core_sharedFFI",
                "include",
                "module.modulemap",
            )
        )
    )

    _write(
        os.path.join(dest_ios, "Resources", "aether_network_config.json"),
        '{"host":"127.0.0.1","port":8080}',
    )
    _write(
        os.path.join(
            dest_ios, "Resources", "_aether", "bundles", "bundle.ios.latest.pb"
        ),
        "bundle",
    )

    pbx_path = scaffolder.stage_ios_xcodeproj(
        dest_ios,
        {
            "version": "1.5.0",
            "ios": {
                "bundle_id": "dev.aetherux.app",
                "build_number": "7",
                "team_id": "TEAM123456",
            },
        },
        "Aether",
        packages=[],
        scripting_enabled=True,
    )
    self.assertTrue(os.path.isfile(pbx_path))
    pbx_text = self._read(pbx_path)
    self.assertIn(
        'productType = "com.apple.product-type.application";', pbx_text
    )
    self.assertIn('PRODUCT_BUNDLE_IDENTIFIER = "dev.aetherux.app";', pbx_text)
    self.assertIn('MARKETING_VERSION = "1.5.0";', pbx_text)
    self.assertIn('CURRENT_PROJECT_VERSION = "7";', pbx_text)
    self.assertIn('DEVELOPMENT_TEAM = "TEAM123456";', pbx_text)
    self.assertIn("-laether_client_core_shared", pbx_text)
    self.assertNotIn('path = "Resources";', pbx_text)
    self.assertIn('path = "Resources/_aether";', pbx_text)
    self.assertIn('path = "Resources/aether_network_config.json";', pbx_text)
    scheme_path = os.path.join(
        dest_ios,
        "Aether.xcodeproj",
        "xcshareddata",
        "xcschemes",
        "Aether.xcscheme",
    )
    self.assertTrue(os.path.isfile(scheme_path))
    self.assertIn('BlueprintName = "Aether"', self._read(scheme_path))
    self.assertIn("name = Aether;", pbx_text)
    self.assertIn("productName = Aether;", pbx_text)
    self.assertIn("path = Aether.app;", pbx_text)

    # Custom multi-word app name (e.g. "Three-Live Studio") derives clean PascalCase names
    # across iOS Xcode project, scheme, SwiftUI @main entry, Package.swift, and Android Gradle.
    self.assertEqual(
        scaffolder.app_product_name({"name": "Three-Live Studio"}),
        "ThreeLiveStudio",
    )
    self.assertEqual(
        scaffolder.app_product_name(
            {"name": "Three-Live Studio", "ios": {"product_name": "Studio"}},
            platform="ios",
        ),
        "Studio",
    )
    self.assertEqual(scaffolder.app_product_name({}), "AetherApp")
    self.assertEqual(scaffolder.app_product_name({"name": "2048 Game"}), "App2048Game")

    studio_ios = os.path.join(self.tmp, "studio_ios")
    _write(
        os.path.join(studio_ios, "Sources", "AetherApp.swift"),
        "import SwiftUI\n@main\nstruct AetherApp: App {\n  var body: some Scene {}\n}\n",
    )
    scaffolder.stage_apple_app_entry(studio_ios, "ThreeLiveStudio")
    self.assertFalse(
        os.path.exists(os.path.join(studio_ios, "Sources", "AetherApp.swift"))
    )
    studio_entry = os.path.join(
        studio_ios, "Sources", "ThreeLiveStudioApp.swift"
    )
    self.assertTrue(os.path.isfile(studio_entry))
    self.assertIn("struct ThreeLiveStudioApp: App", self._read(studio_entry))

    studio_pbx = scaffolder.stage_ios_xcodeproj(
        studio_ios,
        {
            "name": "Three-Live Studio",
            "version": "0.1.0",
            "ios": {"bundle_id": "com.google.threelive.studio"},
        },
        "studio",
        packages=[],
        scripting_enabled=True,
    )
    self.assertTrue(
        studio_pbx.endswith(
            os.path.join("ThreeLiveStudio.xcodeproj", "project.pbxproj")
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                studio_ios,
                "ThreeLiveStudio.xcodeproj",
                "xcshareddata",
                "xcschemes",
                "ThreeLiveStudio.xcscheme",
            )
        )
    )
    studio_pkg = native_view_packages.swift_package_manifest(
        [], platform="ios", app_name="ThreeLiveStudio"
    )
    self.assertIn('name: "ThreeLiveStudio"', studio_pkg)
    self.assertIn('targets: ["ThreeLiveStudio"]', studio_pkg)

    studio_android = os.path.join(self.tmp, "studio_android")
    _write(
        os.path.join(studio_android, "settings.gradle.kts"),
        'rootProject.name = "aether_app"\ninclude(":app")\n',
    )
    scaffolder.stage_app_strings(
        studio_android, {"name": "Three-Live Studio"}, "studio"
    )
    self.assertIn(
        'rootProject.name = "ThreeLiveStudio"',
        self._read(os.path.join(studio_android, "settings.gradle.kts")),
    )
    self.assertIn(
        '<string name="app_name">Three-Live Studio</string>',
        self._read(
            os.path.join(
                studio_android, "app", "src", "main", "res", "values", "strings.xml"
            )
        ),
    )

    ios_pkg = native_view_packages.swift_package_manifest([], platform="ios")
    self.assertIn('name: "AetherUXSdk"', ios_pkg)
    self.assertIn('name: "aether_client_core_shared"', ios_pkg)
    self.assertIn('name: "aether_client_core_sharedFFI"', ios_pkg)
    macos_pkg = native_view_packages.swift_package_manifest(
        [], platform="macos", core_lib_name="aether_client_core_shared_lean"
    )
    self.assertIn(".executableTarget(", macos_pkg)
    self.assertIn("-laether_client_core_shared_lean", macos_pkg)

  def test_copy_writable_and_make_tree_writable_replace_readonly_files(self):
    src_file = os.path.join(self.tmp, "ro_src", "AetherApp.swift")
    dst_dir = os.path.join(self.tmp, "ro_dst", "Sources")
    dst_file = os.path.join(dst_dir, "AetherApp.swift")
    _write(src_file, "// updated\n")
    os.chmod(src_file, 0o444)
    _write(dst_file, "// stale\n")
    os.chmod(dst_file, 0o444)

    scaffolder._copy_writable(src_file, dst_file)
    self.assertEqual(self._read(dst_file), "// updated\n")
    self.assertTrue(stat.S_IMODE(os.stat(dst_file).st_mode) & stat.S_IWUSR)

    os.chmod(dst_file, 0o444)
    scaffolder._make_tree_writable(os.path.join(self.tmp, "ro_dst"))
    self.assertTrue(stat.S_IMODE(os.stat(dst_file).st_mode) & stat.S_IWUSR)

  def test_route_mode_defaults_to_dev_and_switches_to_production_for_release(
      self,
  ):
    saved = {
        k: os.environ.get(k)
        for k in ("AETHER_MODE", "AETHER_PROD", "AETHER_RELEASE")
    }
    try:
      for k in saved:
        os.environ.pop(k, None)
      self.assertEqual(scaffolder.route_mode(), "dev")

      os.environ["AETHER_MODE"] = "production"
      self.assertEqual(scaffolder.route_mode(), "production")

      os.environ["AETHER_MODE"] = "dev"
      self.assertEqual(scaffolder.route_mode(), "dev")

      os.environ.pop("AETHER_MODE", None)
      os.environ["AETHER_RELEASE"] = "1"
      self.assertEqual(scaffolder.route_mode(), "production")

      os.environ.pop("AETHER_RELEASE", None)
      os.environ["AETHER_PROD"] = "1"
      self.assertEqual(scaffolder.route_mode(), "production")
    finally:
      for k, v in saved.items():
        if v is None:
          os.environ.pop(k, None)
        else:
          os.environ[k] = v

  def test_blank_scaffold_defaults_app_icon_with_empty_custom_entries(self):
    out_root = os.path.join(self.tmp, "out_blank_icon")
    os.environ["AETHER_OUT_ROOT"] = out_root
    self.addCleanup(os.environ.pop, "AETHER_OUT_ROOT", None)

    starter_app = os.path.join(self.tmp, "starter_app")
    ok, _ = self.quietly(
        lambda: scaffolder.scaffold_app(
            starter_app,
            custom_name="StarterApp",
            force=False,
            template="blank",
            dialect="compose",
        )
    )
    self.assertTrue(ok)
    cfg = json.loads(
        self._read(os.path.join(starter_app, "aether_app_config.json"))
    )
    self.assertEqual(cfg.get("app_icon"), "src/icon.svg")
    self.assertEqual(
        cfg.get("icons", {}).get("custom", {}).get("entries"),
        {},
    )
    icon_svg_path = os.path.join(starter_app, "src", "icon.svg")
    self.assertTrue(os.path.isfile(icon_svg_path))
    self.assertIn('viewBox="0 0 32 32"', self._read(icon_svg_path))
    self.assertFalse(os.path.exists(os.path.join(starter_app, "src", "icons")))
    self.assertFalse(os.path.exists(os.path.join(starter_app, "dist")))
    staged_dist = os.path.join(out_root, "apps", "starter_app", "dist")
    self.assertTrue(os.path.isfile(os.path.join(staged_dist, "favicon.svg")))
    self.assertTrue(os.path.isfile(os.path.join(staged_dist, "icon.svg")))
    self.assertTrue(os.path.isfile(os.path.join(staged_dist, "favicon.ico")))
    self.assertTrue(os.path.isfile(os.path.join(staged_dist, "icon-192.png")))
    self.assertTrue(os.path.isfile(os.path.join(staged_dist, "icon-512.png")))

    # Android launcher resources generated even without ImageMagick installed
    android_res = os.path.join(
        out_root, "apps", "starter_app", "android", "app", "src", "main", "res"
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(android_res, "mipmap-anydpi-v26", "ic_launcher.xml")
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(android_res, "drawable", "ic_launcher_background.xml")
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(android_res, "mipmap-xxxhdpi", "ic_launcher.png")
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                android_res, "mipmap-xxxhdpi", "ic_launcher_foreground.png"
            )
        )
    )

    # iOS AppIcon.appiconset generated with opaque RGB24 PNGs + pbxproj link
    ios_root = os.path.join(out_root, "apps", "starter_app", "ios")
    appicon_dir = os.path.join(
        ios_root, "Assets.xcassets", "AppIcon.appiconset"
    )
    self.assertTrue(os.path.isfile(os.path.join(appicon_dir, "Contents.json")))
    icon_1024 = os.path.join(appicon_dir, "icon-1024.png")
    self.assertTrue(os.path.isfile(icon_1024))
    with open(icon_1024, "rb") as f:
      png_hdr = f.read(32)
    self.assertEqual(png_hdr[:8], b"\x89PNG\r\n\x1a\n")
    # Byte 25 in standard PNG IHDR is color_type: 2 == RGB24 (no alpha channel).
    self.assertEqual(png_hdr[25], 2)
    pbxproj = self._read(
        os.path.join(ios_root, "StarterApp.xcodeproj", "project.pbxproj")
    )
    self.assertIn("Assets.xcassets", pbxproj)
    self.assertIn("ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;", pbxproj)

  def test_precompress_dist_skips_native_mobile_icon_trees(self):
    dist_dir = os.path.join(self.tmp, "dist_precompress")
    bg_xml = (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
        '    android:width="108dp" android:height="108dp"\n'
        '    android:viewportWidth="108" android:viewportHeight="108">\n'
        '    <path android:fillColor="#FFFFFF"'
        ' android:pathData="M0,0h108v108h-108z" />\n'
        "</vector>\n"
    )
    round_xml = (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        '<adaptive-icon'
        ' xmlns:android="http://schemas.android.com/apk/res/android">\n'
        '    <background'
        ' android:drawable="@drawable/ic_launcher_background" />\n'
        '    <foreground'
        ' android:drawable="@mipmap/ic_launcher_foreground" />\n'
        "</adaptive-icon>\n"
    )
    ios_contents = json.dumps(
        {
            "images": [
                {
                    "size": "1024x1024",
                    "idiom": "ios-marketing",
                    "filename": "icon-1024.png",
                    "scale": "1x",
                }
            ],
            "info": {"version": 1, "author": "aether"},
        },
        indent=2,
    )
    _write(
        os.path.join(
            dist_dir, "android", "res", "drawable", "ic_launcher_background.xml"
        ),
        bg_xml,
    )
    _write(
        os.path.join(
            dist_dir,
            "android",
            "res",
            "mipmap-anydpi-v26",
            "ic_launcher_round.xml",
        ),
        round_xml,
    )
    _write(
        os.path.join(
            dist_dir,
            "ios",
            "Assets.xcassets",
            "AppIcon.appiconset",
            "Contents.json",
        ),
        ios_contents,
    )
    _write(
        os.path.join(dist_dir, "index.html"),
        "<!doctype html><html><body>" + ("hello " * 40) + "</body></html>",
    )

    with contextlib.redirect_stdout(io.StringIO()):
      build_common.precompress_dist(dist_dir)

    self.assertTrue(os.path.isfile(os.path.join(dist_dir, "index.html.gz")))
    self.assertFalse(
        os.path.exists(
            os.path.join(
                dist_dir,
                "android",
                "res",
                "drawable",
                "ic_launcher_background.xml.gz",
            )
        )
    )
    self.assertFalse(
        os.path.exists(
            os.path.join(
                dist_dir,
                "android",
                "res",
                "mipmap-anydpi-v26",
                "ic_launcher_round.xml.gz",
            )
        )
    )
    self.assertFalse(
        os.path.exists(
            os.path.join(
                dist_dir,
                "ios",
                "Assets.xcassets",
                "AppIcon.appiconset",
                "Contents.json.gz",
            )
        )
    )
    manifest = json.loads(
        self._read(os.path.join(dist_dir, "static_manifest.json"))
    )
    self.assertIn("index.html", manifest["files"])
    self.assertNotIn(
        "android/res/drawable/ic_launcher_background.xml", manifest["files"]
    )
    self.assertNotIn(
        "ios/Assets.xcassets/AppIcon.appiconset/Contents.json",
        manifest["files"],
    )

  def test_stage_mobile_assets_skips_and_purges_precompressed_sidecars(self):
    dist_dir = os.path.join(self.tmp, "dist_sidecars")
    dest_android = os.path.join(self.tmp, "android_harness")
    dest_ios = os.path.join(self.tmp, "ios_harness")

    _write(
        os.path.join(
            dist_dir, "android", "res", "drawable", "ic_launcher_background.xml"
        ),
        "<vector/>",
    )
    _write(
        os.path.join(
            dist_dir,
            "android",
            "res",
            "drawable",
            "ic_launcher_background.xml.gz",
        ),
        "stale-gz",
    )
    _write(
        os.path.join(
            dist_dir,
            "android",
            "res",
            "mipmap-anydpi-v26",
            "ic_launcher_round.xml",
        ),
        "<adaptive-icon/>",
    )
    _write(
        os.path.join(
            dist_dir,
            "android",
            "res",
            "mipmap-anydpi-v26",
            "ic_launcher_round.xml.br",
        ),
        "stale-br",
    )
    _write(os.path.join(dist_dir, "images", "logo.svg"), "<svg/>")
    _write(os.path.join(dist_dir, "images", "logo.svg.br"), "stale-br")
    _write(
        os.path.join(
            dist_dir,
            "ios",
            "Assets.xcassets",
            "AppIcon.appiconset",
            "Contents.json",
        ),
        "{}",
    )
    _write(
        os.path.join(
            dist_dir,
            "ios",
            "Assets.xcassets",
            "AppIcon.appiconset",
            "Contents.json.gz",
        ),
        "stale-gz",
    )

    # Pre-existing stale sidecars in the destination harness must be purged.
    stale_dest_res_gz = os.path.join(
        dest_android,
        "app",
        "src",
        "main",
        "res",
        "drawable",
        "ic_launcher_background.xml.gz",
    )
    stale_dest_img_br = os.path.join(
        dest_android, "app", "src", "main", "assets", "images", "logo.svg.br"
    )
    stale_dest_ios_gz = os.path.join(
        dest_ios, "Assets.xcassets", "AppIcon.appiconset", "Contents.json.gz"
    )
    _write(stale_dest_res_gz, "old-gz")
    _write(stale_dest_img_br, "old-br")
    _write(stale_dest_ios_gz, "old-gz")

    scaffolder.stage_mobile_assets(self.app, dest_android, dist_dir)
    scaffolder.stage_ios_mobile_assets(self.app, dest_ios, dist_dir)

    self.assertTrue(
        os.path.isfile(
            os.path.join(
                dest_android,
                "app",
                "src",
                "main",
                "res",
                "drawable",
                "ic_launcher_background.xml",
            )
        )
    )
    self.assertFalse(os.path.exists(stale_dest_res_gz))
    self.assertFalse(
        os.path.exists(
            os.path.join(
                dest_android,
                "app",
                "src",
                "main",
                "res",
                "mipmap-anydpi-v26",
                "ic_launcher_round.xml.br",
            )
        )
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                dest_android,
                "app",
                "src",
                "main",
                "assets",
                "images",
                "logo.svg",
            )
        )
    )
    self.assertFalse(os.path.exists(stale_dest_img_br))
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                dest_ios,
                "Assets.xcassets",
                "AppIcon.appiconset",
                "Contents.json",
            )
        )
    )
    self.assertFalse(os.path.exists(stale_dest_ios_gz))

  def test_package_host_functions_auto_registered_and_staged(self):
    app = os.path.join(self.tmp, "hf_app")
    pkg_dir = os.path.join(app, "src", "native_views", "DemoView")
    _write(
        os.path.join(pkg_dir, "aether_native_view.json"),
        json.dumps({
            "name": "@acme/demo-view",
            "version": "1.0.0",
            "contract": "^3",
            "component": "DemoView",
            "host_functions": {
                "demoView.ping": {
                    "description": "Pings the demo view.",
                    "platforms": ["web", "android", "ios", "macos"],
                }
            },
            "android": {
                "sources": ["android/*.kt"],
                "register": "dev.acme.registerDemoView",
                "register_host_functions": "dev.acme.registerDemoViewHost",
            },
            "ios": {
                "sources": ["ios/*.swift"],
                "register": "registerDemoView",
                "register_host_functions": "registerDemoViewHost",
            },
            "web": {
                "entry": "web/web.html",
                "host_functions": "web/demo_host.js",
            },
        }),
    )
    _write(
        os.path.join(pkg_dir, "android", "DemoView.kt"),
        "package dev.acme\nfun registerDemoView() {}\nfun registerDemoViewHost() {}\n",
    )
    _write(
        os.path.join(pkg_dir, "ios", "DemoView.swift"),
        "func registerDemoView() {}\nfunc registerDemoViewHost() {}\n",
    )
    _write(os.path.join(pkg_dir, "web", "web.html"), "<div></div>")
    _write(os.path.join(pkg_dir, "web", "demo_host.js"), "// host\n")
    cfg = {
        "client_version": "v1",
        "native_views": {"@acme/demo-view": {"path": "./src/native_views/DemoView"}},
    }
    packages, _ = self.quietly(scaffolder.resolve_native_view_packages, app, cfg)

    android = os.path.join(self.tmp, "hf_android")
    self.quietly(
        scaffolder.stage_native_views_and_registry, app, android, packages, cfg
    )
    with open(
        os.path.join(
            android,
            "app",
            "src",
            "main",
            "java",
            "com",
            "google",
            "aetherux",
            "app",
            "native",
            "NativeViewsRegistry.kt",
        )
    ) as f:
      kt = f.read()
    self.assertIn("import dev.acme.registerDemoViewHost", kt)
    self.assertIn("registerDemoViewHost()", kt)

    for plat, fn in (
        ("ios", scaffolder.stage_ios_native_views_and_registry),
        ("macos", scaffolder.stage_macos_native_views_and_registry),
    ):
      dest = os.path.join(self.tmp, f"hf_{plat}")
      self.quietly(fn, app, dest, packages, cfg)
      with open(
          os.path.join(dest, "Sources", "Native", "NativeViewsRegistry.swift")
      ) as f:
        self.assertIn("registerDemoViewHost()", f.read())

    dist_nv = os.path.join(self.tmp, "hf_dist", "native_views")
    self.quietly(
        native_view_packages.stage_web, packages, dist_nv, [app], "v1"
    )
    self.assertTrue(
        os.path.isfile(os.path.join(dist_nv, "DemoView", "web", "demo_host.js"))
    )
    with open(os.path.join(dist_nv, "native_views.json")) as f:
      stamp = json.load(f)
    self.assertFalse(stamp["host_functions"]["demoView.ping"]["allowUntrusted"])
    self.assertEqual(
        stamp["host_functions_scripts"],
        ["/native_views/DemoView/web/demo_host.js"],
    )

    # Symlink escape in web.host_functions is rejected during load_package.
    outside = os.path.join(self.tmp, "escape_host.js")
    _write(outside, "// outside\n")
    link_pkg = os.path.join(self.tmp, "escape_pkg")
    _write(
        os.path.join(link_pkg, "aether_native_view.json"),
        json.dumps({
            "name": "@acme/escape",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Escape",
            "web": {"entry": "web/web.html", "host_functions": "web/host.js"},
        }),
    )
    _write(os.path.join(link_pkg, "web", "web.html"), "<div></div>")
    os.symlink(outside, os.path.join(link_pkg, "web", "host.js"))
    with self.assertRaisesRegex(
        native_view_packages.PackageError, "escapes package root"
    ):
      native_view_packages.load_package(link_pkg, {"path": "./escape_pkg"})

  def test_host_functions_confinement_with_files_linked_one_by_one(self):
    """A build tree may link every package file to its own unrelated directory."""
    files = {
        "aether_native_view.json": json.dumps({
            "name": "@aether/linked",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Linked",
            "web": {"entry": "web/web.html", "host_functions": "web/host.js"},
        }),
        "web/web.html": "<div></div>",
        "web/host.js": "// host\n",
    }
    root = os.path.join(self.tmp, "linked_root", "linked")
    for n, (rel, content) in enumerate(files.items()):
      stored = os.path.join(self.tmp, "store", str(n), "blob")
      _write(stored, content)
      link = os.path.join(root, *rel.split("/"))
      os.makedirs(os.path.dirname(link), exist_ok=True)
      os.symlink(stored, link)

    pkg = native_view_packages.load_package(root, {"first_party": "*"})
    self.assertEqual(pkg.name, "@aether/linked")
    for source in ({"path": "./linked"}, {"npm": "linked"}, {"git": "x"}):
      with self.assertRaisesRegex(
          native_view_packages.PackageError, "escapes package root"
      ):
        native_view_packages.load_package(root, source)


if __name__ == "__main__":
  unittest.main()
