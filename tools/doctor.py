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

from __future__ import annotations

"""Aether Toolchain Diagnostics and Prerequisite Checker (Doctor).

Validates required and optional compilers, runtime environments, and SDKs,
providing OS-specific remediation instructions when tools are missing.
"""

import argparse
import os
import platform
import shutil
import subprocess
import sys


def get_version(command: list[str]) -> str:
  """Runs a version check command and extracts a clean single-line version."""
  try:
    res = subprocess.run(
        command, capture_output=True, text=True, timeout=3, check=False
    )
    output = (res.stdout.strip() or res.stderr.strip()).split("\n")[0]
    return output
  except Exception:
    return "unknown version"


def detect_os() -> str:
  """Detects the host OS distribution to suggest tailored package manager commands."""
  sys_name = platform.system().lower()
  if sys_name == "darwin":
    return "macos"
  if sys_name == "linux":
    if os.path.exists("/etc/os-release"):
      try:
        with open("/etc/os-release") as f:
          content = f.read().lower()
          if "ubuntu" in content or "debian" in content:
            return "debian"
          if "arch" in content:
            return "arch"
          if "fedora" in content or "rhel" in content or "centos" in content:
            return "fedora"
      except Exception:
        pass
    return "linux_generic"
  if sys_name == "windows":
    return "windows"
  return "generic"


def get_bazelisk_download_url() -> str:
  """Returns the official Bazelisk binary URL for the current OS and CPU architecture."""
  sys_name = platform.system().lower()
  machine = platform.machine().lower()
  arch = "arm64" if machine in ("arm64", "aarch64") else "amd64"
  os_slug = "darwin" if sys_name == "darwin" else "linux"
  return f"https://github.com/bazelbuild/bazelisk/releases/latest/download/bazelisk-{os_slug}-{arch}"


def get_install_command(tool_key: str, os_type: str) -> str:
  """Returns the recommended copy-paste installation command per tool and OS."""
  has_brew = shutil.which("brew") is not None
  bazelisk_url = get_bazelisk_download_url()
  bazel_curl_cmd = (
      f"mkdir -p ~/.local/bin && curl -fsSL {bazelisk_url}"
      " -o ~/.local/bin/bazel && chmod +x ~/.local/bin/bazel"
  )
  if has_brew:
    bazel_macos_cmd = (
        f"{bazel_curl_cmd}  (or: brew install bazelisk / ./bin/aether doctor"
        " --fix)"
    )
  else:
    bazel_macos_cmd = f"{bazel_curl_cmd}  (or run: ./bin/aether doctor --fix)"
  commands = {
      "rust": {
          "macos": (
              'curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh'
          ),
          "debian": (
              'curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh'
          ),
          "arch": "sudo pacman -S rust",
          "fedora": "sudo dnf install rust cargo",
          "generic": (
              'curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh'
          ),
      },
      "bazel": {
          "macos": bazel_macos_cmd,
          "debian": f"{bazel_curl_cmd}  (or run: ./bin/aether doctor --fix)",
          "arch": "sudo pacman -S bazel",
          "fedora": "sudo dnf install bazel",
          "generic": (
              f"{bazel_curl_cmd}  (or see"
              " https://github.com/bazelbuild/bazelisk)"
          ),
      },
      "node": {
          "macos": "brew install node  (or via nvm: nvm install 20)",
          "debian": (
              "sudo apt install -y nodejs npm  (or via nvm: nvm install 20)"
          ),
          "arch": "sudo pacman -S nodejs npm",
          "fedora": "sudo dnf install nodejs npm",
          "generic": (
              "Install Node.js 20+: https://nodejs.org or via"
              " https://github.com/nvm-sh/nvm"
          ),
      },
      "esbuild": {
          "macos": (
              "curl -fsSL"
              " https://registry.npmjs.org/@esbuild/darwin-arm64/-/darwin-arm64-0.23.0.tgz"
              " | tar -xz && mkdir -p ~/.local/bin && mv package/bin/esbuild"
              " ~/.local/bin/  (or brew install esbuild)"
          ),
          "debian": (
              "curl -fsSL"
              " https://registry.npmjs.org/@esbuild/linux-x64/-/linux-x64-0.23.0.tgz"
              " | tar -xz && mkdir -p ~/.local/bin && mv package/bin/esbuild"
              " ~/.local/bin/  (or sudo apt install -y esbuild)"
          ),
          "arch": "sudo pacman -S esbuild  (or npm install -g esbuild)",
          "fedora": "sudo dnf install esbuild  (or npm install -g esbuild)",
          "generic": (
              "Download standalone esbuild from"
              " https://esbuild.github.io/getting-started/#download-a-build (or"
              " install Node.js: https://nodejs.org)"
          ),
      },
      "java": {
          "macos": (
              "brew install openjdk@21  (or via SDKMAN: sdk install java"
              " 21-tem)"
          ),
          "debian": (
              "sudo apt install -y openjdk-21-jdk  (or via SDKMAN: sdk install"
              " java 21-tem)"
          ),
          "arch": "sudo pacman -S jdk-openjdk",
          "fedora": "sudo dnf install java-21-openjdk-devel",
          "generic": (
              "Install JDK 17/21+: https://adoptium.net or via"
              " https://sdkman.io"
          ),
      },
      "swift": {
          "macos": "xcode-select --install",
          "generic": "Install Swift: https://www.swift.org/install/",
      },
      "android": {
          "generic": (
              "Install Android Studio & command-line tools:"
              " https://developer.android.com/studio and export ANDROID_HOME"
          ),
      },
      "flutter": {
          "macos": (
              "brew install --cask flutter  (or see"
              " https://docs.flutter.dev/get-started/install)"
          ),
          "generic": (
              "Install Flutter SDK 3.24+:"
              " https://docs.flutter.dev/get-started/install"
          ),
      },
  }
  tool_dict = commands.get(tool_key, {})
  return tool_dict.get(os_type, tool_dict.get("generic", "See official installation guide."))


def detect_java():
  """Detects valid Java JDK runtime, checking JAVA_HOME, Android Studio JBR, and system paths."""
  jh = os.environ.get("JAVA_HOME")
  if jh and os.path.exists(os.path.join(jh, "bin", "java")):
    ver = get_version([os.path.join(jh, "bin", "java"), "-version"])
    if ver and "Unable to locate" not in ver:
      return os.path.join(jh, "bin", "java"), ver, jh

  if sys.platform == "darwin":
    as_candidates = [
        "/Applications/Android Studio.app/Contents/jbr/Contents/Home",
        "/Applications/Android Studio Preview.app/Contents/jbr/Contents/Home",
        "/Applications/Android Studio Canary.app/Contents/jbr/Contents/Home",
        "/Applications/Android Studio.app/Contents/jre/Contents/Home",
        "/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home",
        "/opt/homebrew/opt/openjdk@17/libexec/openjdk.jdk/Contents/Home",
    ]
    for cand in as_candidates:
      cand_java = os.path.join(cand, "bin", "java")
      if os.path.exists(cand_java):
        ver = get_version([cand_java, "-version"])
        if ver and "Unable to locate" not in ver:
          os.environ["JAVA_HOME"] = cand
          os.environ["PATH"] = os.path.join(cand, "bin") + os.pathsep + os.environ.get("PATH", "")
          return cand_java, f"{ver} (Android Studio JDK)", cand

  java_path = shutil.which("java")
  if java_path:
    ver = get_version([java_path, "-version"])
    if ver and "Unable to locate a Java Runtime" not in ver:
      return java_path, ver, None

  return None, None, None


def run_doctor(quiet: bool = False, fix: bool = False) -> int:
  """Runs the diagnostic checks and returns exit code (0 if ready, 1 if missing required)."""
  project_root = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
  is_bazel = (
      os.path.exists(os.environ.get("AETHER_OUT_ROOT", ""))
      or shutil.which("bazel") is not None
      or shutil.which("bazelisk") is not None
  )
  os_type = detect_os()

  # Ensure user binary paths (~/.cargo/bin and ~/.local/bin) are searched
  local_bin_dir = os.path.expanduser("~/.local/bin")
  user_bin_dirs = [
      os.path.expanduser("~/.cargo/bin"),
      local_bin_dir,
  ]
  current_path_dirs = os.environ.get("PATH", "").split(os.pathsep)
  for udir in user_bin_dirs:
    if (os.path.exists(udir) or fix) and udir not in current_path_dirs:
      os.environ["PATH"] = udir + os.pathsep + os.environ.get("PATH", "")
      current_path_dirs.insert(0, udir)

  if fix:
    prebuilt_bundler_check = os.path.exists(
        os.path.join(project_root, "bin", "aether_bundler")
    ) or os.path.exists(
        os.path.join(os.environ.get("AETHER_OUT_ROOT", ""), "tools", "aether_bundler")
    )
    if (
        not prebuilt_bundler_check
        and not shutil.which("bazelisk")
        and not shutil.which("bazel")
        and shutil.which("curl")
    ):
      try:
        os.makedirs(local_bin_dir, exist_ok=True)
        target_bazel = os.path.join(local_bin_dir, "bazel")
        url = get_bazelisk_download_url()
        if not quiet:
          print(f"  📥 [--fix] Downloading Bazelisk from {url} -> {target_bazel}...")
        subprocess.run(["curl", "-fsSL", url, "-o", target_bazel], check=True)
        os.chmod(target_bazel, 0o755)
      except Exception as e:
        if not quiet:
          print(f"  ⚠️  [--fix] Failed to auto-install Bazelisk: {e}")

  # Check Required Toolchains
  tools = []

  # Python 3
  py_path = shutil.which("python3")
  py_ver = sys.version.split()[0]
  py_ok = sys.version_info >= (3, 9)
  tools.append({
      "name": "Python 3",
      "required": True,
      "found": py_path is not None and py_ok,
      "path": py_path,
      "version": f"Python {py_ver}",
      "fix": "Upgrade to Python 3.9+: https://python.org",
  })

  # Bazel / Bazelisk (required when building from a source checkout without prebuilt bin/aether_bundler)
  prebuilt_bundler = os.path.exists(os.path.join(project_root, "bin", "aether_bundler")) or os.path.exists(
      os.path.join(os.environ.get("AETHER_OUT_ROOT", ""), "tools", "aether_bundler")
  )
  bazel_path = shutil.which("bazelisk") or shutil.which("bazel")
  if bazel_path:
    bazel_ver = get_version([bazel_path, "--version"])
    tools.append({
        "name": "Bazel / Bazelisk",
        "required": True,
        "found": True,
        "path": bazel_path,
        "version": bazel_ver,
        "fix": get_install_command("bazel", os_type),
    })
  elif prebuilt_bundler:
    tools.append({
        "name": "Bazel / Bazelisk",
        "required": False,
        "found": True,
        "path": "Prebuilt Binaries",
        "version": "Prebuilt aether_bundler detected",
        "fix": get_install_command("bazel", os_type),
    })
  else:
    tools.append({
        "name": "Bazel / Bazelisk",
        "required": True,
        "found": False,
        "path": None,
        "version": None,
        "fix": get_install_command("bazel", os_type),
    })

  # Rust / Cargo
  cargo_path = shutil.which("cargo")
  rustc_path = shutil.which("rustc")
  if cargo_path and rustc_path:
    cargo_ver = get_version(["cargo", "--version"])
    tools.append({
        "name": "Rust & Cargo",
        "required": True,
        "found": True,
        "path": cargo_path,
        "version": cargo_ver,
        "fix": get_install_command("rust", os_type),
    })
  elif is_bazel:
    tools.append({
        "name": "Rust Engine",
        "required": True,
        "found": True,
        "path": "Hermetic Bazel Toolchain",
        "version": "rules_rust (Hermetic)",
        "fix": "",
    })
  else:
    tools.append({
        "name": "Rust & Cargo",
        "required": True,
        "found": False,
        "path": None,
        "version": None,
        "fix": get_install_command("rust", os_type),
    })

  # Node.js or esbuild
  node_path = shutil.which("node")
  esbuild_path = shutil.which("esbuild")
  if esbuild_path:
    es_ver = get_version(["esbuild", "--version"])
    tools.append({
        "name": "TypeScript / JS Bundler",
        "required": True,
        "found": True,
        "path": esbuild_path,
        "version": f"esbuild {es_ver}",
        "fix": get_install_command("esbuild", os_type),
    })
  elif node_path:
    node_ver = get_version(["node", "--version"])
    tools.append({
        "name": "TypeScript / JS Runtime",
        "required": True,
        "found": True,
        "path": node_path,
        "version": node_ver,
        "fix": get_install_command("node", os_type),
    })
  elif is_bazel:
    tools.append({
        "name": "TypeScript Bundler",
        "required": True,
        "found": True,
        "path": "Hermetic esbuild",
        "version": "bazel",
        "fix": "",
    })
  else:
    tools.append({
        "name": "TypeScript / JS Bundler",
        "required": True,
        "found": False,
        "path": None,
        "version": None,
        "fix": get_install_command("esbuild", os_type),
    })

  # Java JDK
  java_path, java_ver, java_home_found = detect_java()
  if java_path and java_ver:
    tools.append({
        "name": "Java JDK",
        "required": True,
        "found": True,
        "path": java_path,
        "version": java_ver,
        "fix": get_install_command("java", os_type),
    })
  elif is_bazel:
    tools.append({
        "name": "Java JDK",
        "required": True,
        "found": True,
        "path": "Hermetic JDK Toolchain",
        "version": "Java 21 (Hermetic)",
        "fix": "",
    })
  else:
    tools.append({
        "name": "Java JDK",
        "required": True,
        "found": False,
        "path": None,
        "version": None,
        "fix": get_install_command("java", os_type),
    })

  # Optional Tools
  swift_path = shutil.which("swift")
  tools.append({
      "name": "Swift Toolchain",
      "required": False,
      "found": swift_path is not None,
      "path": swift_path,
      "version": get_version(["swift", "--version"]) if swift_path else None,
      "fix": get_install_command("swift", os_type),
  })

  android_home = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
  adb_path = shutil.which("adb")
  android_found = bool(android_home and os.path.exists(android_home)) or (adb_path is not None)
  tools.append({
      "name": "Android SDK",
      "required": False,
      "found": android_found,
      "path": android_home or adb_path,
      "version": "Android SDK detected" if android_found else None,
      "fix": get_install_command("android", os_type),
  })

  flutter_path = shutil.which("flutter")
  tools.append({
      "name": "Flutter SDK",
      "required": False,
      "found": flutter_path is not None,
      "path": flutter_path,
      "version": (
          get_version(["flutter", "--version"]) if flutter_path else None
      ),
      "fix": get_install_command("flutter", os_type),
  })

  # Gradle Wrapper check
  gradlew_path = os.path.join(project_root, "gradlew")
  tools.append({
      "name": "Gradle Wrapper",
      "required": False,
      "found": os.path.exists(gradlew_path) and os.access(gradlew_path, os.X_OK),
      "path": gradlew_path if os.path.exists(gradlew_path) else None,
      "version": "Checked-in gradlew" if os.path.exists(gradlew_path) else None,
      "fix": f"chmod +x {gradlew_path}",
  })

  # Native renderers for `aether fit --render-cmd` (tools/fit/harnesses/). Optional:
  # nothing else needs them. The React adapter needs Node + Playwright; the SwiftUI
  # adapter needs Xcode on macOS (`xcrun`); Compose and Flutter reuse the SDKs above.
  playwright_path = shutil.which("playwright")
  node_found = shutil.which("node") is not None
  playwright_found = playwright_path is not None or (
      node_found
      and subprocess.run(
          ["node", "-e", "require.resolve('playwright')"],
          stdout=subprocess.DEVNULL,
          stderr=subprocess.DEVNULL,
          check=False,
      ).returncode
      == 0
  )
  tools.append({
      "name": "Playwright (aether fit --render-cmd, React)",
      "required": False,
      "found": playwright_found,
      "path": playwright_path,
      "version": "Playwright detected" if playwright_found else None,
      "fix": (
          "npm install -D playwright esbuild && npx playwright install chromium"
      ),
  })
  xcrun_path = shutil.which("xcrun")
  if os_type == "macos":
    tools.append({
        "name": "Xcode (aether fit --render-cmd, SwiftUI)",
        "required": False,
        "found": xcrun_path is not None,
        "path": xcrun_path,
        "version": "xcrun detected" if xcrun_path else None,
        "fix": "xcode-select --install  (or install Xcode from the App Store)",
    })

  missing_required = [t for t in tools if t["required"] and not t["found"]]

  if quiet:
    return 1 if missing_required else 0

  # Pretty Formatted Terminal Output
  c_cyan = "\033[1;36m"
  c_green = "\033[32m"
  c_red = "\033[31m"
  c_yellow = "\033[33m"
  c_bold = "\033[1m"
  c_reset = "\033[0m"

  print(f"\n{c_cyan}╔══════════════════════════════════════════════════════════════════╗{c_reset}")
  print(f"{c_cyan}║              🩺 Aether Toolchain Diagnostics (Doctor)            ║{c_reset}")
  print(f"{c_cyan}╚══════════════════════════════════════════════════════════════════╝{c_reset}")
  print(f"  {c_bold}Host OS:{c_reset} {platform.system()} ({platform.machine()}) | {c_bold}Workspace:{c_reset} {'Bazel/Hermetic' if is_bazel else 'Open-Source/Git'}\n")

  print(f"  {c_bold}Core Required Toolchains:{c_reset}")
  for t in tools:
    if not t["required"]:
      continue
    if t["found"]:
      print(f"    {c_green}✓{c_reset} {c_bold}{t['name']:<24}{c_reset} {t['version']}")
    else:
      print(f"    {c_red}✗{c_reset} {c_bold}{t['name']:<24}{c_reset} {c_red}MISSING{c_reset}")

  print(f"\n  {c_bold}Optional Mobile Platforms & Tools:{c_reset}")
  for t in tools:
    if t["required"]:
      continue
    if t["found"]:
      print(f"    {c_green}✓{c_reset} {c_bold}{t['name']:<24}{c_reset} {t['version']}")
    else:
      print(f"    {c_yellow}-{c_reset} {c_bold}{t['name']:<24}{c_reset} {c_yellow}Not found (optional){c_reset}")

  print(f"\n{c_cyan}──────────────────────────────────────────────────────────────────{c_reset}")

  if missing_required:
    print(f"\n{c_red}❌ Missing Required Prerequisites:{c_reset}")
    for t in missing_required:
      print(f"  • {c_bold}{t['name']}:{c_reset} {t['fix']}")
    print(f"\n{c_yellow}Please install the missing tools above and rerun `make doctor` or `make build`.{c_reset}\n")
    return 1

  if fix:
    print(f"\n{c_green}🛠️  Running automatic project-local fixes (--fix)...{c_reset}")
    if os.path.exists(gradlew_path):
      try:
        os.chmod(gradlew_path, 0o755)
        print(f"  {c_green}✓{c_reset} Made ./gradlew executable")
      except Exception as e:
        print(f"  {c_red}✗{c_reset} Failed to chmod gradlew: {e}")

    pkg_json = os.path.join(project_root, "package.json")
    if os.path.exists(pkg_json) and shutil.which("npm"):
      print(f"  📦 Installing local npm dependencies...")
      subprocess.run(["npm", "install", "--silent"], cwd=project_root, check=False)

  print(f"\n{c_green}✨ All required toolchains are installed and ready to build Aether!{c_reset}\n")
  return 0


def main():
  parser = argparse.ArgumentParser(description="Aether Toolchain Diagnostics")
  parser.add_argument(
      "--quiet", "-q", action="store_true", help="Quiet mode (exit code only)"
  )
  parser.add_argument(
      "--fix", "-f", action="store_true", help="Attempt automatic project setup fixes"
  )
  args = parser.parse_args()
  sys.exit(run_doctor(quiet=args.quiet, fix=args.fix))


if __name__ == "__main__":
  main()
