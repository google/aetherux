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

"""Unit tests for connected client tracking and CLI output in tools/dev_runner.py."""

import io
import json
import os
import sys
import unittest
from unittest.mock import MagicMock, patch

# Add parent directory of tools to sys.path
SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
TOOLS_DIR = os.path.dirname(SCRIPT_DIR)
PROJECT_ROOT = os.path.dirname(TOOLS_DIR)
if TOOLS_DIR not in sys.path:
  sys.path.insert(0, TOOLS_DIR)

from dev_runner import DevRunner  # pylint: disable=g-import-not-at-top


class TestDevRunnerClientTracking(unittest.TestCase):
  """Tests client tracking delta detection, summaries, and device output."""

  def setUp(self):
    super().setUp()
    self.runner = DevRunner(
        project_root=PROJECT_ROOT,
        app_target="apps/tutorial",
        port=8080,
        host="127.0.0.1",
        background=True,
    )

  def test_format_clients_summary_empty(self):
    self.runner.connected_clients = {}
    summary = self.runner._format_clients_summary()
    self.assertIn("0 connected", summary)
    self.assertIn("scan QR above", summary)

  def test_format_clients_summary_mixed_transports(self):
    self.runner.connected_clients = {
        "android-1": {
            "id": "android-1",
            "platform": "android",
            "device_name": "Pixel 8 Pro",
            "transport": "sse",
            "route": "/",
        },
        "studio-1": {
            "id": "studio-1",
            "platform": "studio",
            "device_name": "Aether Studio",
            "transport": "polling",
            "route": "/studio",
        },
        "ios-1": {
            "id": "ios-1",
            "platform": "ios",
            "device_name": "iPhone 16 Pro",
            "transport": "sse",
            "route": "/home",
        },
    }
    summary = self.runner._format_clients_summary()
    self.assertIn("3 connected", summary)
    self.assertIn("1 Android [SSE]", summary)
    self.assertIn("1 Studio [Polling]", summary)
    self.assertIn("1 Ios [SSE]", summary)

  def test_client_deltas_connect_and_disconnect(self):
    # Step 1: Initial empty state
    self.runner.connected_clients = {}

    # Step 2: New SSE client and Polling client connect
    new_clients = {
        "sse-android": {
            "id": "sse-android",
            "platform": "android",
            "device_name": "Google Pixel 8",
            "transport": "sse",
            "route": "/dashboard",
        },
        "poll-studio": {
            "id": "poll-studio",
            "platform": "studio",
            "device_name": "Aether Studio (Chrome)",
            "transport": "polling",
            "route": "/workbench",
        },
    }

    captured_out = io.StringIO()
    with patch("sys.stdout", captured_out):
      self.runner._handle_client_deltas(new_clients, total=2)

    output = captured_out.getvalue()
    self.assertIn("Client connected:", output)
    self.assertIn("Android (Google Pixel 8)", output)
    self.assertIn("[SSE]", output)
    self.assertIn("Studio (Aether Studio (Chrome))", output)
    self.assertIn("[Polling (Proxy)]", output)
    self.assertIn("active", output)
    self.assertIn("2", output)
    self.assertEqual(len(self.runner.connected_clients), 2)

    # Step 3: Studio disconnects, Android stays
    after_disconnect = {
        "sse-android": new_clients["sse-android"],
    }
    captured_out_2 = io.StringIO()
    with patch("sys.stdout", captured_out_2):
      self.runner._handle_client_deltas(after_disconnect, total=1)

    output_2 = captured_out_2.getvalue()
    self.assertIn("Client disconnected:", output_2)
    self.assertIn("Studio (Aether Studio (Chrome))", output_2)
    self.assertIn("active", output_2)
    self.assertIn("1", output_2)
    self.assertEqual(len(self.runner.connected_clients), 1)
    self.assertIn("sse-android", self.runner.connected_clients)

  def test_print_connected_devices_empty(self):
    self.runner.connected_clients = {}
    with patch.object(self.runner, "fetch_connected_clients", return_value={"clients": [], "total_clients": 0}):
      captured_out = io.StringIO()
      with patch("sys.stdout", captured_out):
        self.runner.print_connected_devices()

      output = captured_out.getvalue()
      self.assertIn("Connected Devices (0 active)", output)
      self.assertIn("No client devices currently connected", output)

  def test_print_connected_devices_populated(self):
    mock_data = {
        "total_clients": 2,
        "clients": [
            {
                "id": "dev-1",
                "platform": "android",
                "device_name": "Pixel 9",
                "transport": "sse",
                "remote_addr": "192.168.1.50:45678",
                "route": "/profile",
                "uptime_seconds": 125,
            },
            {
                "id": "dev-2",
                "platform": "studio",
                "device_name": "Aether Studio",
                "transport": "polling",
                "remote_addr": "127.0.0.1:51234",
                "route": "/inspect",
                "uptime_seconds": 45,
            },
        ],
    }

    with patch.object(self.runner, "fetch_connected_clients", return_value=mock_data):
      captured_out = io.StringIO()
      with patch("sys.stdout", captured_out):
        self.runner.print_connected_devices()

      output = captured_out.getvalue()
      self.assertIn("Connected Devices (2 active)", output)
      self.assertIn("Android", output)
      self.assertIn("Pixel 9", output)
      self.assertIn("SSE (Stream)", output)
      self.assertIn("/profile", output)
      self.assertIn("2m 5s", output)
      self.assertIn("Studio", output)
      self.assertIn("Aether Studio", output)
      self.assertIn("Polling (Proxy)", output)
      self.assertIn("/inspect", output)
      self.assertIn("45s", output)

  def test_fetch_connected_clients_success(self):
    payload = {
        "status": "ok",
        "total_clients": 1,
        "clients": [{"id": "client-abc", "platform": "web"}],
    }
    mock_resp = MagicMock()
    mock_resp.status = 200
    mock_resp.read.return_value = json.dumps(payload).encode("utf-8")
    mock_resp.__enter__.return_value = mock_resp
    mock_resp.__exit__.return_value = False

    with patch("urllib.request.urlopen", return_value=mock_resp):
      data = self.runner.fetch_connected_clients()
      self.assertIsNotNone(data)
      self.assertEqual(data["total_clients"], 1)
      self.assertEqual(data["clients"][0]["id"], "client-abc")

  def test_fetch_connected_clients_failure_resilience(self):
    with patch("urllib.request.urlopen", side_effect=Exception("Connection refused")):
      data = self.runner.fetch_connected_clients()
      self.assertIsNone(data)

  def test_trigger_reload_dispatches_request(self):
    self.runner.connected_clients = {
        "c1": {"id": "c1", "platform": "android", "transport": "sse"}
    }
    mock_resp = MagicMock()
    mock_resp.status = 200
    mock_resp.__enter__.return_value = mock_resp
    mock_resp.__exit__.return_value = False

    with patch("urllib.request.urlopen", return_value=mock_resp) as mock_urlopen:
      captured_out = io.StringIO()
      with patch("sys.stdout", captured_out):
        res = self.runner.trigger_reload()
      self.assertTrue(res)
      self.assertEqual(mock_urlopen.call_count, 1)
      req = mock_urlopen.call_args[0][0]
      self.assertTrue(req.get_full_url().endswith("/_aether/api/v1/reload"))


if __name__ == "__main__":
  unittest.main()
