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

"""Tests for install.sh platform/architecture detection and dry-run URLs."""

import io
import os
import subprocess
import tarfile
import tempfile
import unittest

_REPO_ROOT = os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
)
_INSTALL_SH = os.path.join(_REPO_ROOT, "install.sh")


def _run_install_with_uname(
    sysname: str, machine: str, extra_args: list[str]
) -> subprocess.CompletedProcess[str]:
  with tempfile.TemporaryDirectory() as tmp:
    bin_dir = os.path.join(tmp, "bin")
    home_dir = os.path.join(tmp, "home")
    os.makedirs(bin_dir)
    os.makedirs(home_dir)
    uname_path = os.path.join(bin_dir, "uname")
    with open(uname_path, "w", encoding="utf-8") as f:
      f.write(
          "#!/bin/sh\n"
          'case "$1" in\n'
          f'  -s) printf "%s\\n" "{sysname}" ;;\n'
          f'  -m) printf "%s\\n" "{machine}" ;;\n'
          '  *) exec /bin/uname "$@" ;;\n'
          "esac\n"
      )
    os.chmod(uname_path, 0o755)
    env = dict(os.environ)
    env["PATH"] = f"{bin_dir}:{env.get('PATH', '/usr/bin:/bin')}"
    env["HOME"] = home_dir
    return subprocess.run(
        ["sh", _INSTALL_SH, "--dry-run", "--version", "1.0.0", "--no-modify-path"]
        + extra_args,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )


class InstallShPlatformTest(unittest.TestCase):

  def test_linux_x64_and_arm64_supported(self) -> None:
    cases = [
        ("Linux", "x86_64", "linux-x64", "aether-v1.0.0-linux-x64.tar.gz", []),
        ("Linux", "amd64", "linux-x64", "aether-v1.0.0-linux-x64.tar.gz", []),
        ("Linux", "aarch64", "linux-arm64", "aether-v1.0.0-linux-arm64.tar.gz", []),
        ("Linux", "arm64", "linux-arm64", "aether-v1.0.0-linux-arm64.tar.gz", []),
        (
            "Linux",
            "aarch64",
            "linux-arm64",
            "aether-mcp-v1.0.0-linux-arm64.tar.gz",
            ["--flavor", "mcp"],
        ),
        ("Darwin", "arm64", "darwin-arm64", "aether-v1.0.0-darwin-arm64.tar.gz", []),
    ]
    for sysname, machine, platform, archive, extra_args in cases:
      with self.subTest(sysname=sysname, machine=machine, extra_args=extra_args):
        res = _run_install_with_uname(sysname, machine, extra_args)
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        self.assertIn(f"Detected target platform: {platform}", res.stdout)
        self.assertIn(archive, res.stdout)

  def test_unsupported_linux_arch_and_os_report_arm64(self) -> None:
    arch_res = _run_install_with_uname("Linux", "armv7l", [])
    self.assertNotEqual(arch_res.returncode, 0)
    self.assertIn("x86_64 and arm64", arch_res.stderr)

    os_res = _run_install_with_uname("FreeBSD", "amd64", [])
    self.assertNotEqual(os_res.returncode, 0)
    self.assertIn("Linux (x86_64, arm64)", os_res.stderr)

  def test_fish_shell_writes_fish_path_syntax_idempotently(self) -> None:
    with tempfile.TemporaryDirectory() as tmp:
      home_dir = os.path.join(tmp, "home")
      install_dir = os.path.join(home_dir, ".aether")
      fish_cfg = os.path.join(home_dir, ".config", "fish", "config.fish")
      os.makedirs(os.path.dirname(fish_cfg), exist_ok=True)
      with open(fish_cfg, "w", encoding="utf-8") as f:
        f.write("# existing fish config\n")

      archive = os.path.join(tmp, "aether-test.tar.gz")
      with tarfile.open(archive, "w:gz") as tar:
        for name, data, mode in (
            ("aether/bin/aether", b"#!/bin/sh\nexit 0\n", 0o755),
            ("aether/version.json", b'{"version": "1.0.0", "flavor": "full"}\n', 0o644),
        ):
          info = tarfile.TarInfo(name)
          info.size = len(data)
          info.mode = mode
          tar.addfile(info, io.BytesIO(data))

      env = dict(os.environ)
      env["HOME"] = home_dir
      env["SHELL"] = "/usr/bin/fish"
      cmd = [
          "sh",
          _INSTALL_SH,
          "--local-archive",
          archive,
          "--install-dir",
          install_dir,
      ]
      for _ in range(2):
        res = subprocess.run(cmd, env=env, capture_output=True, text=True, check=False)
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)

      with open(fish_cfg, encoding="utf-8") as f:
        cfg_text = f.read()
      expected = f'set -gx PATH "{install_dir}/bin" $PATH'
      self.assertEqual(cfg_text.count(expected), 1, cfg_text)
      self.assertNotIn("export PATH=", cfg_text)


if __name__ == "__main__":
  unittest.main()
