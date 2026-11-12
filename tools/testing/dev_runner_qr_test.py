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

"""What the dev server's terminal QR code encodes (`AETHER_QR_FORMAT`)."""

import importlib.util
import os
import sys
import unittest
import urllib.parse

_TOOLS_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, _TOOLS_DIR)


def _load(name):
  spec = importlib.util.spec_from_file_location(
      name, os.path.join(_TOOLS_DIR, f"{name}.py")
  )
  if spec is None or spec.loader is None:
    raise ImportError(f"tools/{name}.py not found")
  module = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(module)
  return module


dev_runner = _load("dev_runner")
SERVER = "http://192.168.1.20:8080/"


class QrCodeTargetTest(unittest.TestCase):

  def test_lan_is_the_default(self):
    self.assertEqual(
        dev_runner.qr_code_target(SERVER, "abc123", ""),
        "http://192.168.1.20:8080/?_aether_token=abc123",
    )
    self.assertEqual(
        dev_runner.qr_code_target(SERVER, "abc123", "lan"),
        "http://192.168.1.20:8080/?_aether_token=abc123",
    )
    self.assertEqual(dev_runner.qr_code_target(SERVER, None, ""), SERVER)
    self.assertEqual(
        dev_runner.qr_code_target("http://h:1/?x=1", "t", "lan"),
        "http://h:1/?x=1&_aether_token=t",
    )

  def test_app_wraps_the_server_in_an_open_link_fragment(self):
    target = dev_runner.qr_code_target(SERVER, "abc123", "APP")
    base, _, fragment = target.partition("#")
    self.assertEqual(base, "https://aetherux.dev/open")
    params = urllib.parse.parse_qs(fragment)
    self.assertEqual(params, {"url": [SERVER], "t": ["abc123"]})
    # Nothing about the server is in the part a browser sends to aetherux.dev.
    self.assertNotIn("192.168", base)
    self.assertEqual(
        dev_runner.qr_code_target(SERVER, None, "app"),
        "https://aetherux.dev/open#url=http%3A%2F%2F192.168.1.20%3A8080%2F",
    )


if __name__ == "__main__":
  unittest.main()
