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

"""Tests for bin/aether symlink resolution and standalone distro discovery."""

import json
import os
import shutil
import subprocess
import tempfile
import unittest

_REPO_ROOT = os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
)
_BIN_AETHER = os.path.join(_REPO_ROOT, "bin", "aether")


def _write_exe(path: str, content: str) -> None:
  os.makedirs(os.path.dirname(path), exist_ok=True)
  with open(path, "w", encoding="utf-8") as f:
    f.write(content)
  os.chmod(path, 0o755)


class BinAetherSymlinkTest(unittest.TestCase):

  def _make_distro(self, root: str) -> str:
    distro = os.path.join(root, "opt", "aether")
    os.makedirs(os.path.join(distro, "bin"), exist_ok=True)
    os.makedirs(os.path.join(distro, "lib", "tools"), exist_ok=True)
    os.makedirs(os.path.join(distro, "lib", "runtime", "src"), exist_ok=True)
    shutil.copyfile(_BIN_AETHER, os.path.join(distro, "bin", "aether"))
    os.chmod(os.path.join(distro, "bin", "aether"), 0o755)
    with open(os.path.join(distro, "version.json"), "w", encoding="utf-8") as f:
      f.write('{"version":"1.0.0","flavor":"full"}\n')
    _write_exe(
        os.path.join(distro, "lib", "tools", "doctor.py"),
        "import json, os, sys\n"
        "keys = ['AETHER_HOME', 'AETHER_TOOLS_DIR', 'AETHER_TEMPLATES_DIR',\n"
        "        'AETHER_ASSETS_DIR', 'AETHER_RUNTIME_SRC',\n"
        "        'AETHER_HARNESS_DIR', 'AETHER_VERSION_JSON']\n"
        "print(json.dumps({'argv': sys.argv[1:], 'env': {k: os.environ.get(k) for k in keys}}))\n",
    )
    _write_exe(
        os.path.join(distro, "bin", "aether_render"),
        "#!/usr/bin/env python3\n"
        "import json, os, sys\n"
        "print(json.dumps({'argv': sys.argv[1:],\n"
        "                  'harness': os.environ.get('AETHER_HARNESS_DIR'),\n"
        "                  'version': os.environ.get('AETHER_VERSION_JSON')}))\n",
    )
    return distro

  def _clean_env(self) -> dict[str, str]:
    env = dict(os.environ)
    for k in (
        "AETHER_ROOT",
        "AETHER_OUT_ROOT",
        "AETHER_HOME",
        "AETHER_TOOLS_DIR",
        "AETHER_TEMPLATES_DIR",
        "AETHER_ASSETS_DIR",
        "AETHER_RUNTIME_SRC",
        "AETHER_HARNESS_DIR",
        "AETHER_VERSION_JSON",
    ):
      env.pop(k, None)
    return env

  def test_symlink_invocation_resolves_standalone_distro(self) -> None:
    with tempfile.TemporaryDirectory() as tmp:
      root = os.path.realpath(tmp)
      distro = self._make_distro(root)
      work = os.path.join(root, "work")
      os.makedirs(work)

      abs_link = os.path.join(root, "usr", "local", "bin", "aether")
      os.makedirs(os.path.dirname(abs_link), exist_ok=True)
      os.symlink(os.path.join(distro, "bin", "aether"), abs_link)

      rel_link = os.path.join(root, "rel", "aether")
      os.makedirs(os.path.dirname(rel_link), exist_ok=True)
      os.symlink(os.path.join("..", "opt", "aether", "bin", "aether"), rel_link)

      hop_link = os.path.join(root, "hop", "aether")
      os.makedirs(os.path.dirname(hop_link), exist_ok=True)
      os.symlink(abs_link, hop_link)

      env = self._clean_env()
      for label, link in (
          ("absolute", abs_link),
          ("relative", rel_link),
          ("chained", hop_link),
      ):
        with self.subTest(symlink=label):
          doc = subprocess.run(
              [link, "doctor", "--json"],
              cwd=work,
              env=env,
              capture_output=True,
              text=True,
              check=False,
          )
          self.assertEqual(doc.returncode, 0, doc.stderr + doc.stdout)
          payload = json.loads(doc.stdout)
          self.assertEqual(payload["argv"], ["--json"])
          self.assertEqual(payload["env"]["AETHER_HOME"], distro)
          self.assertEqual(
              payload["env"]["AETHER_TOOLS_DIR"],
              os.path.join(distro, "lib", "tools"),
          )
          self.assertEqual(
              payload["env"]["AETHER_TEMPLATES_DIR"],
              os.path.join(distro, "lib", "templates"),
          )
          self.assertEqual(
              payload["env"]["AETHER_ASSETS_DIR"],
              os.path.join(distro, "lib", "assets"),
          )
          self.assertEqual(
              payload["env"]["AETHER_RUNTIME_SRC"],
              os.path.join(distro, "lib", "runtime", "src"),
          )
          self.assertEqual(
              payload["env"]["AETHER_HARNESS_DIR"],
              os.path.join(distro, "lib", "harnesses"),
          )
          self.assertEqual(
              payload["env"]["AETHER_VERSION_JSON"],
              os.path.join(distro, "version.json"),
          )

          mcp = subprocess.run(
              [link, "mcp", "--help"],
              cwd=work,
              env=env,
              capture_output=True,
              text=True,
              check=False,
          )
          self.assertEqual(mcp.returncode, 0, mcp.stderr + mcp.stdout)
          mcp_payload = json.loads(mcp.stdout)
          self.assertEqual(mcp_payload["argv"], ["mcp", "--help"])
          self.assertEqual(
              mcp_payload["harness"], os.path.join(distro, "lib", "harnesses")
          )
          self.assertEqual(
              mcp_payload["version"], os.path.join(distro, "version.json")
          )


if __name__ == "__main__":
  unittest.main()
