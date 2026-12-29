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

"""Tests for bin/aether shell-to-Python argument quoting with special characters."""

import json
import os
import shutil
import subprocess
import tempfile
import time
import unittest

_REPO_ROOT = os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
)
_BIN_AETHER = os.path.join(_REPO_ROOT, "bin", "aether")


class BinAetherQuotingTest(unittest.TestCase):

  def _clean_env(self) -> dict[str, str]:
    env = dict(os.environ)
    for k in ("AETHER_ROOT", "AETHER_OUT_ROOT", "AETHER_HOME", "AETHER_TOOLS_DIR"):
      env.pop(k, None)
    return env

  def test_get_config_val_handles_single_quotes_in_path(self) -> None:
    with tempfile.TemporaryDirectory() as tmp:
      proj = os.path.join(tmp, "dev's app")
      os.makedirs(proj)
      with open(os.path.join(proj, "aether_app_config.json"), "w", encoding="utf-8") as f:
        json.dump({"server": {"host": "127.0.0.1", "port": 18089}}, f)

      res = subprocess.run(
          [_BIN_AETHER, "dev", "status"],
          cwd=proj,
          env=self._clean_env(),
          capture_output=True,
          text=True,
          check=False,
      )
      self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
      self.assertIn("port 18089", res.stdout)

  def test_clean_handles_single_quotes_in_app_folder(self) -> None:
    with tempfile.TemporaryDirectory() as tmp:
      proj = os.path.join(tmp, "repo's root")
      os.makedirs(os.path.join(proj, "bin"))
      os.makedirs(os.path.join(proj, "tools"))
      shutil.copyfile(_BIN_AETHER, os.path.join(proj, "bin", "aether"))
      os.chmod(os.path.join(proj, "bin", "aether"), 0o755)
      with open(os.path.join(proj, "tools", "build_common.py"), "w", encoding="utf-8") as f:
        f.write(
            "import json\n"
            "print(json.dumps({'app_folder': \"apps/o'brien\"}))\n"
        )

      res = subprocess.run(
          [os.path.join(proj, "bin", "aether"), "clean", "o'brien"],
          cwd=proj,
          env=self._clean_env(),
          capture_output=True,
          text=True,
          check=False,
      )
      self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
      self.assertIn("apps/o'brien", res.stdout)

  def test_server_start_handles_single_quotes_in_project_root(self) -> None:
    with tempfile.TemporaryDirectory() as tmp:
      proj = os.path.join(tmp, "repo's root")
      os.makedirs(os.path.join(proj, "bin"))
      os.makedirs(os.path.join(proj, "server"))
      shutil.copyfile(_BIN_AETHER, os.path.join(proj, "bin", "aether"))
      os.chmod(os.path.join(proj, "bin", "aether"), 0o755)

      out_json = os.path.join(proj, "invoked.json")
      server_stub = os.path.join(proj, "server", "aether_server")
      with open(server_stub, "w", encoding="utf-8") as f:
        f.write(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            f"with open({out_json!r}, 'w', encoding='utf-8') as out:\n"
            "    json.dump({'cwd': os.getcwd(), 'argv': sys.argv[1:]}, out)\n"
        )
      os.chmod(server_stub, 0o755)

      dummy = subprocess.Popen(["sleep", "30"])
      with open(os.path.join(proj, "server.pid"), "w", encoding="utf-8") as f:
        f.write(str(dummy.pid))
      try:
        res = subprocess.run(
            [os.path.join(proj, "bin", "aether"), "server", "start"],
            cwd=proj,
            env=self._clean_env(),
            capture_output=True,
            text=True,
            check=False,
        )
      finally:
        if dummy.poll() is None:
          dummy.kill()
        dummy.wait()
      self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
      deadline = time.monotonic() + 5.0
      while not os.path.exists(out_json) and time.monotonic() < deadline:
        time.sleep(0.05)
      self.assertTrue(os.path.exists(out_json), res.stderr + res.stdout)
      with open(out_json, encoding="utf-8") as f:
        data = json.load(f)
      self.assertEqual(os.path.realpath(data["cwd"]), os.path.realpath(proj))
      self.assertIn("--project-root", data["argv"])
      idx = data["argv"].index("--project-root")
      self.assertEqual(
          os.path.realpath(data["argv"][idx + 1]), os.path.realpath(proj)
      )
      self.assertIn("--mode", data["argv"])


if __name__ == "__main__":
  unittest.main()
