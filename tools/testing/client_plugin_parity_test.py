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

"""Bidirectional 4-platform parity ratchet for cross-platform `Aether.*` APIs.

Unlike `aether_surface_test.py` (which only checks that top-level keys of the
mobile Boa bootstrap appear in `aether.d.ts`), this test checks that each
tracked runtime API is actually wired across all four client runtimes:
`web`, `android`, `ios`, and `flutter`.

Known, unimplemented platform gaps live in
`tools/testing/testdata/client_plugin_parity_gaps.json`. The ratchet is strict
in both directions:
  - A missing platform NOT recorded in `client_plugin_parity_gaps.json` fails.
  - A recorded gap whose checks now pass ALSO fails so stale gaps are deleted.
"""

import json
import os
import re
from typing import Callable
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", ".."))
_GAPS_PATH = os.path.join(
    _THIS_DIR, "testdata", "client_plugin_parity_gaps.json"
)
_PLATFORMS: tuple[str, ...] = ("web", "android", "ios", "flutter")


def _read(*rel_parts: str) -> str:
  path = os.path.join(_PROJECT_ROOT, *rel_parts)
  with open(path, "r", encoding="utf-8") as f:
    return f.read()


def _check_all(
    rel_path: tuple[str, ...], checks: list[tuple[str, str]]
) -> list[str]:
  """Returns human-readable descriptions for every regex missing in a file."""
  text = _read(*rel_path)
  missing: list[str] = []
  joined = "/".join(rel_path)
  for label, pattern in checks:
    if not re.search(pattern, text, re.S):
      missing.append(f"{joined}: missing {label}")
  return missing


def _file_picker_web() -> list[str]:
  return _check_all(
      ("client", "web", "runtime", "src", "plugins", "device.ts"),
      [
          ("showFilePicker export", r"\bexport\s+function\s+showFilePicker\b"),
          ("win.Aether.device registration", r"win\.Aether\.device\b"),
          ("sys.device.file_picker state write", r"sys\.device\.file_picker"),
          ("route trust gate inside showFilePicker", r"isRouteTrusted\(\)"),
      ],
  ) + _check_all(
      ("client", "web", "runtime", "aether.d.ts"),
      [
          ("FilePickerResult interface", r"\binterface\s+FilePickerResult\b"),
      ],
  )


def _file_picker_android() -> list[str]:
  return _check_all(
      (
          "client",
          "android",
          "compose",
          "sdk",
          "src",
          "com",
          "google",
          "aetherux",
          "render",
          "NativePlugins.kt",
      ),
      [
          ("FILE_PICKER dispatch arm", r"RequestCase\.FILE_PICKER\b"),
          ("isTrusted guard", r"!isTrusted"),
          ("sys.device.file_picker state write", r"sys\.device\.file_picker"),
          ("ClientPluginResult.files resolution", r"ClientPluginResult\.files"),
      ],
  )


def _file_picker_ios() -> list[str]:
  return _check_all(
      ("client", "ios", "swiftui", "sdk", "NativePlugins.swift"),
      [
          ("filePicker dispatch arm", r"case\s+\.filePicker\b"),
          (
              "DeviceHardware.shared.showFilePicker",
              r"DeviceHardware\.shared\.showFilePicker\b",
          ),
          ("sys.device.file_picker state write", r"sys\.device\.file_picker"),
          ("aetherFilePickerResultJson resolution", r"aetherFilePickerResultJson"),
      ],
  ) + _check_all(
      ("client", "ios", "swiftui", "sdk", "PlatformAdapters.swift"),
      [
          (
              "filename-extension UTType fallback (e.g. .glb)",
              r"UTType\(\s*filenameExtension:",
          ),
      ],
  )


def _file_picker_flutter() -> list[str]:
  return _check_all(
      (
          "client",
          "flutter",
          "sdk",
          "lib",
          "src",
          "widgets",
          "action_dispatcher.dart",
      ),
      [
          ("FilePicker tag 18 dispatch arm", r"case\s+18:"),
          ("sys.device.file_picker state write", r"sys\.device\.file_picker"),
          (
              "ClientPluginResult.files resolution",
              r"ClientPluginResult\.files\b",
          ),
      ],
  ) + _check_all(
      ("client", "flutter", "sdk", "lib", "src", "ffi", "core_bridge.dart"),
      [
          (
              "async plugin result FFI binding",
              r"c_aether_aot_resolve_plugin_result_cursor\b",
          ),
      ],
  )


def _subscribe_boa() -> list[str]:
  return _check_all(
      ("core", "src", "boa_bootstrap_js.rs"),
      [
          ("Aether.subscribe", r"\bsubscribe\s*:\s*function\b"),
          ("Aether.unsubscribe", r"\bunsubscribe\s*:\s*function\b"),
      ],
  )


def _subscribe_web() -> list[str]:
  return _check_all(
      ("client", "web", "runtime", "src", "plugins", "sse.ts"),
      [
          ("win.Aether.subscribe", r"win\.Aether\.subscribe\s*=\s*subscribe\b"),
          (
              "win.Aether.unsubscribe",
              r"win\.Aether\.unsubscribe\s*=\s*unsubscribe\b",
          ),
      ],
  )


def _subscribe_android() -> list[str]:
  return _subscribe_boa() + _check_all(
      (
          "client",
          "android",
          "compose",
          "sdk",
          "src",
          "com",
          "google",
          "aetherux",
          "render",
          "NativePlugins.kt",
      ),
      [
          ("SSE_SUBSCRIBE dispatch arm", r"RequestCase\.SSE_SUBSCRIBE\b"),
          ("SSE_UNSUBSCRIBE dispatch arm", r"RequestCase\.SSE_UNSUBSCRIBE\b"),
      ],
  )


def _subscribe_ios() -> list[str]:
  return _subscribe_boa() + _check_all(
      ("client", "ios", "swiftui", "sdk", "NativePlugins.swift"),
      [
          ("sseSubscribe dispatch arm", r"case\s+\.sseSubscribe\b"),
          ("sseUnsubscribe dispatch arm", r"case\s+\.sseUnsubscribe\b"),
      ],
  )


def _subscribe_flutter() -> list[str]:
  return _subscribe_boa() + _check_all(
      (
          "client",
          "flutter",
          "sdk",
          "lib",
          "src",
          "widgets",
          "action_dispatcher.dart",
      ),
      [
          ("SseSubscribe dispatch", r"SseSubscribe"),
          ("SseUnsubscribe dispatch", r"SseUnsubscribe"),
      ],
  )


def _host_invoke_boa() -> list[str]:
  return _check_all(
      ("core", "src", "boa_bootstrap_js.rs"),
      [
          ("Aether.host", r"Aether\.host\s*=\s*function\b"),
          ("host.invoke callbackId", r"plugin:\s*'host'"),
      ],
  )


def _host_invoke_web() -> list[str]:
  return _check_all(
      ("client", "web", "runtime", "src", "plugins", "actions.ts"),
      [
          ("HostApi returns Promise", r"Promise<unknown>"),
          ("host.register export", r"win\.Aether\.host\s*=\s*host\b"),
      ],
  ) + _check_all(
      ("client", "web", "runtime", "aether.d.ts"),
      [
          (
              "HostAPI returns Promise<unknown>",
              r"interface\s+HostAPI\s*\{[^}]*Promise<unknown>",
          ),
      ],
  )


def _host_invoke_android() -> list[str]:
  return _host_invoke_boa() + _check_all(
      (
          "client",
          "android",
          "compose",
          "sdk",
          "src",
          "com",
          "google",
          "aetherux",
          "render",
          "NativePlugins.kt",
      ),
      [
          ("HOST_INVOKE dispatch arm", r"RequestCase\.HOST_INVOKE\b"),
          (
              "ClientPluginResult.hostInvoke resolution",
              r"ClientPluginResult\.hostInvoke\b",
          ),
      ],
  )


def _host_invoke_ios() -> list[str]:
  return _host_invoke_boa() + _check_all(
      ("client", "ios", "swiftui", "sdk", "NativePlugins.swift"),
      [
          ("hostInvoke dispatch arm", r"case\s+\.hostInvoke\b"),
          ("hostInvoke result payload", r"\.hostInvoke\(resultJson:"),
      ],
  )


def _host_invoke_flutter() -> list[str]:
  return _host_invoke_boa() + _check_all(
      (
          "client",
          "flutter",
          "sdk",
          "lib",
          "src",
          "widgets",
          "action_dispatcher.dart",
      ),
      [
          ("HostInvoke tag 23 dispatch arm", r"case\s+23:"),
          (
              "ClientPluginResult.hostInvoke resolution",
              r"ClientPluginResult\.hostInvoke\b",
          ),
      ],
  )


def _http_fetch_boa() -> list[str]:
  return _check_all(
      ("core", "src", "boa_bootstrap_js.rs"),
      [
          ("AbortController", r"globalThis\.AbortController\s*="),
          ("AbortSignal", r"globalThis\.AbortSignal\s*="),
          ("http.abort dispatch", r"method:\s*'abort'"),
          ("response headers helper", r"headers:\s*makeFetchHeaders\b"),
      ],
  )


def _http_fetch_web() -> list[str]:
  return _check_all(
      ("client", "web", "runtime", "src", "plugins", "sandbox.ts"),
      [
          ("FETCH_ABORT handler", r"case\s+'FETCH_ABORT':"),
          ("inFlightFetches tracking", r"inFlightFetches"),
      ],
  ) + _check_all(
      ("client", "web", "runtime", "src", "sandbox_runner.ts"),
      [
          ("sandboxed fetch headers", r"makeSandboxHeaders\b"),
          ("sandboxed fetch abort", r"FETCH_ABORT"),
      ],
  )


def _http_fetch_android() -> list[str]:
  return _http_fetch_boa() + _check_all(
      (
          "client",
          "android",
          "compose",
          "sdk",
          "src",
          "com",
          "google",
          "aetherux",
          "render",
          "NativePlugins.kt",
      ),
      [
          ("HTTP_FETCH dispatch arm", r"RequestCase\.HTTP_FETCH\b"),
          ("HTTP_ABORT dispatch arm", r"RequestCase\.HTTP_ABORT\b"),
          ("ActiveFetchRegistry", r"object\s+ActiveFetchRegistry\b"),
          ("isStrictLoopbackHost", r"fun\s+isStrictLoopbackHost\b"),
      ],
  )


def _http_fetch_ios() -> list[str]:
  return _http_fetch_boa() + _check_all(
      ("client", "ios", "swiftui", "sdk", "NativePlugins.swift"),
      [
          ("httpFetch dispatch arm", r"case\s+\.httpFetch\b"),
          ("httpAbort dispatch arm", r"case\s+\.httpAbort\b"),
          ("ActiveFetchRegistry", r"class\s+ActiveFetchRegistry\b"),
          ("isStrictLoopbackHost", r"func\s+isStrictLoopbackHost\b"),
      ],
  )


def _http_fetch_flutter() -> list[str]:
  return _http_fetch_boa() + _check_all(
      (
          "client",
          "flutter",
          "sdk",
          "lib",
          "src",
          "widgets",
          "action_dispatcher.dart",
      ),
      [
          ("HttpFetch tag 12 dispatch arm", r"case\s+12:"),
          ("HttpAbort tag 24 dispatch arm", r"case\s+24:"),
          ("isStrictLoopbackHost", r"isStrictLoopbackHost\b"),
      ],
  )


def _router_location_boa() -> list[str]:
  return _check_all(
      ("core", "src", "boa_bootstrap_js.rs"),
      [
          ("router.replace method", r"method:\s*'replace'"),
          ("router.updateLocation method", r"method:\s*'updateLocation'"),
          ("router.locationSubscribe method", r"method:\s*'locationSubscribe'"),
          ("router.locationUnsubscribe method", r"method:\s*'locationUnsubscribe'"),
      ],
  )


def _router_location_web() -> list[str]:
  return _check_all(
      ("client", "web", "runtime", "src", "plugins", "router_location.ts"),
      [
          ("installRouterLocation", r"export\s+function\s+installRouterLocation\b"),
          ("pushLocation", r"router\.pushLocation\s*="),
          ("replaceLocation", r"router\.replaceLocation\s*="),
          ("onLocationChange", r"router\.onLocationChange\s*="),
      ],
  )


def _router_location_android() -> list[str]:
  return _router_location_boa() + _check_all(
      (
          "client",
          "android",
          "compose",
          "sdk",
          "src",
          "com",
          "google",
          "aetherux",
          "render",
          "NativePlugins.kt",
      ),
      [
          ("ROUTER_REPLACE arm", r"RequestCase\.ROUTER_REPLACE\b"),
          ("ROUTER_UPDATE_LOCATION arm", r"RequestCase\.ROUTER_UPDATE_LOCATION\b"),
          ("RouterLocationRegistry", r"object\s+RouterLocationRegistry\b"),
      ],
  )


def _router_location_ios() -> list[str]:
  return _router_location_boa() + _check_all(
      ("client", "ios", "swiftui", "sdk", "NativePlugins.swift"),
      [
          ("routerReplace arm", r"case\s+\.routerReplace\b"),
          ("routerUpdateLocation arm", r"case\s+\.routerUpdateLocation\b"),
          ("RouterLocationRegistry", r"class\s+RouterLocationRegistry\b"),
      ],
  )


def _router_location_flutter() -> list[str]:
  return _router_location_boa() + _check_all(
      (
          "client",
          "flutter",
          "sdk",
          "lib",
          "src",
          "widgets",
          "action_dispatcher.dart",
      ),
      [
          ("RouterReplace tag 25", r"case\s+25:"),
          ("RouterUpdateLocation tag 26", r"case\s+26:"),
          ("popLocation", r"bool\s+popLocation\s*\("),
      ],
  )


def _secure_storage_boa() -> list[str]:
  return _check_all(
      ("core", "src", "boa_bootstrap_js.rs"),
      [
          ("Aether.secureStorage", r"Aether\.secureStorage\s*="),
          ("secretHeaders forwarding", r"wireOpts\.secretHeaders"),
      ],
  )


def _secure_storage_web() -> list[str]:
  return _check_all(
      ("client", "web", "runtime", "src", "plugins", "secure_storage.ts"),
      [
          ("installSecureStorage", r"export function installSecureStorage"),
          ("secretHeaders wrapper", r"redirect:\s*'error'"),
      ],
  )


def _secure_storage_android() -> list[str]:
  return _secure_storage_boa() + _check_all(
      (
          "client",
          "android",
          "compose",
          "sdk",
          "src",
          "com",
          "google",
          "aetherux",
          "render",
          "NativePlugins.kt",
      ),
      [
          ("SECURE_STORAGE_SET", r"RequestCase\.SECURE_STORAGE_SET\b"),
          ("SECURE_STORAGE_HAS", r"RequestCase\.SECURE_STORAGE_HAS\b"),
          ("SECURE_STORAGE_REMOVE", r"RequestCase\.SECURE_STORAGE_REMOVE\b"),
          ("secretHeadersList", r"secretHeadersList"),
      ],
  )


def _secure_storage_ios() -> list[str]:
  return _secure_storage_boa() + _check_all(
      ("client", "ios", "swiftui", "sdk", "NativePlugins.swift"),
      [
          ("secureStorageSet", r"case\s+\.secureStorageSet\b"),
          ("secureStorageHas", r"case\s+\.secureStorageHas\b"),
          ("secureStorageRemove", r"case\s+\.secureStorageRemove\b"),
          ("secretHeaders", r"req\.secretHeaders"),
      ],
  )


def _secure_storage_flutter() -> list[str]:
  return _secure_storage_boa() + _check_all(
      (
          "client",
          "flutter",
          "sdk",
          "lib",
          "src",
          "widgets",
          "action_dispatcher.dart",
      ),
      [
          ("SecureStorageAdapter", r"class SecureStorageAdapter\b"),
          ("case 29 SecureStorageSet", r"case\s+29:\s*//\s*SecureStorageSet"),
          ("httpSecretHeaders", r"httpSecretHeaders"),
      ],
  )


def _blobs_boa() -> list[str]:
  return _check_all(
      ("core", "src", "boa_bootstrap_js.rs"),
      [
          ("Aether.blobs", r"Aether\.blobs\s*="),
          ("bodyBlobId forwarding", r"wireOpts\.bodyBlobId"),
          ("returnHandles", r"returnHandles"),
      ],
  )


def _blobs_web() -> list[str]:
  return _check_all(
      ("client", "web", "runtime", "src", "plugins", "blobs.ts"),
      [
          ("installBlobs", r"export function installBlobs"),
          ("__ae_blob_urls", r"__ae_blob_urls"),
      ],
  )


def _blobs_android() -> list[str]:
  return _blobs_boa() + _check_all(
      (
          "client",
          "android",
          "compose",
          "sdk",
          "src",
          "com",
          "google",
          "aetherux",
          "render",
          "NativePlugins.kt",
      ),
      [
          ("BLOB_STAT", r"RequestCase\.BLOB_STAT\b"),
          ("BLOB_RELEASE", r"RequestCase\.BLOB_RELEASE\b"),
          ("BLOB_URL", r"RequestCase\.BLOB_URL\b"),
          ("AetherBlobRegistry", r"AetherBlobRegistry"),
      ],
  )


def _blobs_ios() -> list[str]:
  return _blobs_boa() + _check_all(
      ("client", "ios", "swiftui", "sdk", "NativePlugins.swift"),
      [
          ("blobStat", r"case\s+\.blobStat\b"),
          ("blobRelease", r"case\s+\.blobRelease\b"),
          ("blobUrl", r"case\s+\.blobUrl\b"),
          ("AetherBlobRegistry", r"AetherBlobRegistry"),
      ],
  )


def _blobs_flutter() -> list[str]:
  return _blobs_boa() + _check_all(
      (
          "client",
          "flutter",
          "sdk",
          "lib",
          "src",
          "widgets",
          "action_dispatcher.dart",
      ),
      [
          ("case 32 BlobStat", r"case\s+32:\s*//\s*BlobStat"),
          ("case 33 BlobRelease", r"case\s+33:\s*//\s*BlobRelease"),
          ("case 34 BlobUrl", r"case\s+34:\s*//\s*BlobUrl"),
          ("AetherBlobRegistry", r"AetherBlobRegistry"),
      ],
  )


_CHECKS: dict[str, dict[str, Callable[[], list[str]]]] = {
    "device.showFilePicker": {
        "web": _file_picker_web,
        "android": _file_picker_android,
        "ios": _file_picker_ios,
        "flutter": _file_picker_flutter,
    },
    "subscribe": {
        "web": _subscribe_web,
        "android": _subscribe_android,
        "ios": _subscribe_ios,
        "flutter": _subscribe_flutter,
    },
    "host.invoke": {
        "web": _host_invoke_web,
        "android": _host_invoke_android,
        "ios": _host_invoke_ios,
        "flutter": _host_invoke_flutter,
    },
    "http.fetch": {
        "web": _http_fetch_web,
        "android": _http_fetch_android,
        "ios": _http_fetch_ios,
        "flutter": _http_fetch_flutter,
    },
    "router.location": {
        "web": _router_location_web,
        "android": _router_location_android,
        "ios": _router_location_ios,
        "flutter": _router_location_flutter,
    },
    "secureStorage": {
        "web": _secure_storage_web,
        "android": _secure_storage_android,
        "ios": _secure_storage_ios,
        "flutter": _secure_storage_flutter,
    },
    "blobs": {
        "web": _blobs_web,
        "android": _blobs_android,
        "ios": _blobs_ios,
        "flutter": _blobs_flutter,
    },
}


class ClientPluginParityTest(unittest.TestCase):

  def _load_gaps(self) -> dict[str, dict[str, str]]:
    with open(_GAPS_PATH, "r", encoding="utf-8") as f:
      raw = json.load(f)
    self.assertIsInstance(raw, dict)
    return raw

  def test_gaps_file_schema(self) -> None:
    gaps = self._load_gaps()
    for api, entries in gaps.items():
      self.assertIn(api, _CHECKS, f"Unknown API in gaps file: {api!r}")
      self.assertIsInstance(entries, dict)
      for platform, reason in entries.items():
        self.assertIn(
            platform,
            _PLATFORMS,
            f"Unknown platform {platform!r} for API {api!r}",
        )
        self.assertIsInstance(reason, str)
        self.assertTrue(
            reason.strip(), f"Empty gap reason for {api}.{platform}"
        )

  def test_four_platform_parity_ratchet(self) -> None:
    gaps = self._load_gaps()
    unexpected: list[str] = []
    stale: list[str] = []
    for api, platform_checks in _CHECKS.items():
      self.assertEqual(tuple(platform_checks.keys()), _PLATFORMS)
      recorded = gaps.get(api, {})
      for platform, check_fn in platform_checks.items():
        missing = check_fn()
        if missing and platform not in recorded:
          unexpected.append(
              f"{api} [{platform}] is missing:\n  - " + "\n  - ".join(missing)
          )
        elif not missing and platform in recorded:
          stale.append(
              f"{api} [{platform}] now passes; remove stale gap from "
              "tools/testing/testdata/client_plugin_parity_gaps.json"
          )
    self.assertEqual(unexpected, [], "\n\n".join(unexpected))
    self.assertEqual(stale, [], "\n".join(stale))


if __name__ == "__main__":
  unittest.main()
