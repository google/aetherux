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

# =========================================================================
# Aether Developer Synchronization and Execution Utility
# =========================================================================
# Coordinates code synchronization (remote cloud VM or local) and client app execution.

import argparse
import json
import os
import re
import shutil
import subprocess
import sys

# Paths relative to this script
TOOLS_DIR = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.dirname(TOOLS_DIR)
CONFIG_FILENAME = ".aether_sync.json"
CONFIG_PATH = os.path.join(PROJECT_ROOT, CONFIG_FILENAME)


def run_wizard():
  """Runs the interactive configuration wizard to generate .aether_sync.json."""
  print("===================================================")
  print("🧙 Aether Developer Sync Wizard")
  print("===================================================")
  print(
      "Could not find configuration file '.aether_sync.json'. Let's configure"
      " it now."
  )

  config = {}

  print("\nSelect Development Mode:")
  print(
      "  1. split_remote   (Multi-Machine: Remote Cloud VM / Dev Host +"
      " Local Mac / Test Device)"
  )
  print("  2. local_only     (Standalone: Everything runs on this machine)")
  mode_choice = input("Choice [1/2]: ").strip()
  if mode_choice == "2":
    config["mode"] = "local_only"
  else:
    config["mode"] = "split_remote"

  config["target_platform"] = "android"
  choice_plat = (
      input("Select default target platform [android/ios/macos/flutter]: ")
      .strip()
      .lower()
  )
  if choice_plat in ("android", "ios", "macos", "flutter"):
    config["target_platform"] = choice_plat

  config["local_project_dir"] = PROJECT_ROOT
  local_dir_input = input(
      f"Local Project Root Directory [{PROJECT_ROOT}]: "
  ).strip()
  if local_dir_input:
    config["local_project_dir"] = os.path.abspath(local_dir_input)

  if config["mode"] == "split_remote":
    config["remote_host"] = input(
        "Remote Hostname / IP (e.g. dev-vm.example.com or user@10.0.0.5): "
    ).strip()
    while not config["remote_host"]:
      config["remote_host"] = input("⚠️  Remote Hostname is required: ").strip()

    config["remote_project_dir"] = "~/workspace/aether_ux"
    remote_dir_input = input(
        f"Remote Project Directory on Remote Host [{config['remote_project_dir']}]: "
    ).strip()
    if remote_dir_input:
      config["remote_project_dir"] = remote_dir_input

  # Platform specific defaults
  config["android"] = {
      "adb_target_package": "dev.aetherux.app",
      "gradle_task": ":app:assembleDebug",
  }
  config["ios"] = {
      "simulator_device_name": "iPhone 15",
      "bundle_id": "dev.aetherux.app",
      "team_id": "YB8Z4T3273",
  }
  config["macos"] = {
      "bundle_id": "dev.aetherux.app",
      "team_id": "YB8Z4T3273",
  }

  with open(CONFIG_PATH, "w", encoding="utf-8") as f:
    json.dump(config, f, indent=2)
  try:
    global_config = os.path.expanduser("~/.aether_sync.json")
    with open(global_config, "w", encoding="utf-8") as f:
      json.dump(config, f, indent=2)
  except Exception:
    pass
  print(f"\n✅ Configuration saved to: {CONFIG_PATH}")
  print("===================================================\n")
  return config


def _normalize_config(config: dict) -> dict:
  """Migrates legacy package/bundle identifiers in loaded sync configs."""
  android_cfg = config.get("android")
  if isinstance(android_cfg, dict):
    pkg = str(android_cfg.get("adb_target_package", ""))
    if not pkg or pkg.startswith("com.google.aetherux"):
      android_cfg["adb_target_package"] = "dev.aetherux.app"
  ios_cfg = config.get("ios")
  if isinstance(ios_cfg, dict):
    bundle_id = str(ios_cfg.get("bundle_id", ""))
    if not bundle_id or bundle_id.startswith("com.google.aetherux"):
      ios_cfg["bundle_id"] = "dev.aetherux.app"
    if not ios_cfg.get("team_id"):
      ios_cfg["team_id"] = "YB8Z4T3273"
  macos_cfg = config.get("macos")
  if isinstance(macos_cfg, dict):
    bundle_id = str(macos_cfg.get("bundle_id", ""))
    if not bundle_id or bundle_id.startswith("com.google.aetherux"):
      macos_cfg["bundle_id"] = "dev.aetherux.app"
    if not macos_cfg.get("team_id"):
      macos_cfg["team_id"] = "YB8Z4T3273"
  else:
    config["macos"] = {"bundle_id": "dev.aetherux.app", "team_id": "YB8Z4T3273"}
  return config


def load_config():
  """Loads sync configuration, running wizard if file is missing."""
  global_config = os.path.expanduser("~/.aether_sync.json")

  if not os.path.exists(CONFIG_PATH):
    if os.path.exists(global_config):
      try:
        with open(global_config, "r", encoding="utf-8") as f:
          config = _normalize_config(json.load(f))
        with open(CONFIG_PATH, "w", encoding="utf-8") as f:
          json.dump(config, f, indent=2)
        with open(global_config, "w", encoding="utf-8") as f:
          json.dump(config, f, indent=2)
        return config
      except Exception:
        pass
    return run_wizard()

  with open(CONFIG_PATH, "r", encoding="utf-8") as f:
    config = _normalize_config(json.load(f))
    try:
      with open(CONFIG_PATH, "w", encoding="utf-8") as wf:
        json.dump(config, wf, indent=2)
      with open(global_config, "w", encoding="utf-8") as gf:
        json.dump(config, gf, indent=2)
    except Exception:
      pass
    return config


def _is_supported_gradle_java_bin(java_bin: str) -> bool:
  """Returns True if java_bin points to a JDK supported by Gradle 8.x (Java 17..23)."""
  if not java_bin or not os.path.exists(java_bin):
    return False
  try:
    res = subprocess.run(
        [java_bin, "-version"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )
    out = (res.stderr or "") + (res.stdout or "")
    for ver in ("17.", "18.", "19.", "20.", "21.", "22.", "23."):
      if f'version "{ver}' in out or f"version {ver}" in out:
        return True
  except Exception:
    pass
  return False


def _is_supported_gradle_jdk(java_home: str) -> bool:
  """Returns True if java_home points to a JDK supported by Gradle 8.x (Java 17..23)."""
  return _is_supported_gradle_java_bin(os.path.join(java_home, "bin", "java"))


def get_developer_env(config=None):
  """Constructs environment dictionary for subprocess calls with auto-detected JAVA_HOME and ANDROID_HOME."""
  env = os.environ.copy()

  user_configured_jh = (config.get("java_home") if config else None) or env.get("JAVA_HOME")
  path_java = shutil.which("java", path=env.get("PATH"))
  if user_configured_jh and os.path.exists(user_configured_jh) and _is_supported_gradle_jdk(user_configured_jh):
    env["JAVA_HOME"] = user_configured_jh
  elif path_java and _is_supported_gradle_java_bin(path_java):
    # The user's PATH already resolves `java` to a Gradle-compatible JDK (17..23); don't override it.
    env.pop("JAVA_HOME", None)
  elif sys.platform == "darwin":
    java_candidates = [
        "/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home",
        "/opt/homebrew/opt/openjdk@17/libexec/openjdk.jdk/Contents/Home",
        "/usr/local/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home",
        "/usr/local/opt/openjdk@17/libexec/openjdk.jdk/Contents/Home",
        "/Applications/Android Studio.app/Contents/jbr/Contents/Home",
        "/Applications/Android Studio Preview.app/Contents/jbr/Contents/Home",
        os.path.expanduser("~/Applications/Android Studio.app/Contents/jbr/Contents/Home"),
        "/Library/Java/JavaVirtualMachines/zulu-21.jdk/Contents/Home",
        "/Library/Java/JavaVirtualMachines/temurin-21.jdk/Contents/Home",
        "/Library/Java/JavaVirtualMachines/zulu-17.jdk/Contents/Home",
        "/Library/Java/JavaVirtualMachines/temurin-17.jdk/Contents/Home",
    ]
    found_java = None
    for cand in java_candidates:
      if os.path.exists(cand) and _is_supported_gradle_jdk(cand):
        found_java = cand
        break

    if not found_java:
      for ver in ["21.*", "17.*"]:
        try:
          jh_res = subprocess.run(
              ["/usr/libexec/java_home", "-v", ver],
              stdout=subprocess.PIPE,
              stderr=subprocess.PIPE,
              text=True,
              check=False,
          )
          cand = jh_res.stdout.strip() if jh_res.returncode == 0 else ""
          if cand and _is_supported_gradle_jdk(cand):
            found_java = cand
            break
        except Exception:
          pass

    if found_java:
      env["JAVA_HOME"] = found_java
  else:
    linux_candidates = [
        os.path.expanduser("~/jdk21"),
        os.path.expanduser("~/jdk17"),
        "/usr/lib/jvm/java-21-openjdk-amd64",
        "/usr/lib/jvm/java-17-openjdk-amd64",
    ]
    for cand in linux_candidates:
      if os.path.exists(cand) and _is_supported_gradle_jdk(cand):
        env["JAVA_HOME"] = cand
        break

  if "JAVA_HOME" in env and env["JAVA_HOME"]:
    env["PATH"] = f"{env['JAVA_HOME']}/bin:" + env.get("PATH", "")

  # Android SDK detection
  if ("ANDROID_HOME" not in env or not env["ANDROID_HOME"]) and (
      "ANDROID_SDK_ROOT" not in env or not env["ANDROID_SDK_ROOT"]
  ):
    candidates = []
    if sys.platform == "darwin":
      candidates.append(os.path.expanduser("~/Library/Android/sdk"))
    else:
      candidates.append(os.path.expanduser("~/Android/Sdk"))
      candidates.append("/usr/local/android-sdk")

    for sdk_path in candidates:
      if os.path.exists(sdk_path):
        env["ANDROID_HOME"] = sdk_path
        env["ANDROID_SDK_ROOT"] = sdk_path
        break

  sdk_dir = env.get("ANDROID_HOME") or env.get("ANDROID_SDK_ROOT")
  if sdk_dir and os.path.exists(sdk_dir):
    extra_paths = [
        os.path.join(sdk_dir, "platform-tools"),
        os.path.join(sdk_dir, "emulator"),
        os.path.join(sdk_dir, "cmdline-tools/latest/bin"),
    ]
    current_path = env.get("PATH", "")
    path_dirs = current_path.split(os.pathsep)
    for p in extra_paths:
      if os.path.exists(p) and p not in path_dirs:
        path_dirs.insert(0, p)
    env["PATH"] = os.pathsep.join(path_dirs)

  return env


# Where a synced harness reaches the dev server: this machine's loopback, tunneled to the remote.
LOCAL_DEV_SERVER_HOST = "127.0.0.1"
DEV_SERVER_PORT = 8080


def inject_network_config(local_dir: str, remote_host: str, remote_port: int = 8080):
  """Injects remote host connection settings into native mobile harnesses."""
  clean_host = remote_host.split("@")[-1].strip()
  net_cfg = {
      "server_url": f"http://{clean_host}:{remote_port}/",
      "ws_url": f"ws://{clean_host}:{remote_port}/_aether/ws",
      "sse_url": f"http://{clean_host}:{remote_port}/_aether/sse",
      "remote_host": clean_host,
      "remote_port": remote_port,
      "host": clean_host,
      "port": remote_port,
      # A synced harness talks to a live dev server: the server's routes first.
      "mode": "dev",
  }

  out_root = os.environ.get(
      "AETHER_OUT_ROOT", os.path.join(local_dir, "bazel-bin")
  )
  targets = [
      os.path.join(
          local_dir,
          "apps/aetherux/android/app/src/main/assets/aether_network_config.json",
      ),
      os.path.join(
          local_dir, "apps/aetherux/ios/Resources/aether_network_config.json"
      ),
      os.path.join(
          local_dir, "apps/aetherux/macos/Resources/aether_network_config.json"
      ),
      os.path.join(
          local_dir, "apps/aetherux/flutter/assets/aether_network_config.json"
      ),
      os.path.join(
          out_root,
          "apps/aetherux/android/app/src/main/assets/aether_network_config.json",
      ),
      os.path.join(
          out_root, "apps/aetherux/ios/Resources/aether_network_config.json"
      ),
      os.path.join(
          out_root, "apps/aetherux/macos/Resources/aether_network_config.json"
      ),
      os.path.join(
          out_root, "apps/aetherux/flutter/assets/aether_network_config.json"
      ),
  ]

  for target in targets:
    if os.path.exists(os.path.dirname(target)):
      try:
        os.makedirs(os.path.dirname(target), exist_ok=True)
        if os.path.lexists(target) and not os.access(target, os.W_OK):
          try:
            os.chmod(target, 0o644)
          except OSError:
            os.unlink(target)
        with open(target, "w", encoding="utf-8") as f:
          json.dump(net_cfg, f, indent=2)
        print(f"  🔌 [Network Config] Pointed mobile harness to dev server: http://{clean_host}:{remote_port}/")
      except Exception as e:
        print(f"  ⚠️  Failed to inject network config at {target}: {e}")


def handle_sync(args):
  """Synchronizes workspace files between remote development host and local machine."""
  config = load_config()
  raw_plat = getattr(args, "platform", None) or config.get("target_platform", "android")
  platform = str(raw_plat)

  print(f"\n🚀 [Sync] Synchronizing Aether workspace for {platform.upper()}...")

  if config.get("mode") == "split_remote":
    host = str(config.get("remote_host", ""))
    remote_dir = str(config.get("remote_project_dir", "~/workspace/aether_ux")).rstrip("/")
    local_dir = str(config.get("local_project_dir", PROJECT_ROOT)).rstrip("/")

    print(f"📥 Pulling incremental updates from {host}:{remote_dir} -> {local_dir}...")

    # Ensure all local files are writable so rsync --delete can remove stale directories
    try:
      subprocess.run(["chmod", "-R", "u+w", local_dir], check=False)
    except Exception:
      pass

    rsync_cmd = [
        "rsync",
        "-avz",
        "--chmod=Du+w,Fu+w",
        "--force",
        "--delete",
        "--exclude=.git",
        "--exclude=.hg",
        "--exclude=.aether_sync.json",
        "--exclude=.gradle",
        "--exclude=build/",
        "--exclude=bazel-out/",
        "--exclude=bazel-genfiles/",
        "--exclude=bazel-testlogs/",
        "--exclude=target/",
        "--exclude=node_modules/",
        "--exclude=scratch/",
        "--exclude=*.pyc",
        "--exclude=__pycache__/",
        "-e",
        "ssh -o ControlPath=none -o ClearAllForwardings=yes",
        f"{host}:{remote_dir}/",
        f"{local_dir}/",
    ]

    subprocess.run(rsync_cmd, check=True)
    try:
      subprocess.run(["chmod", "-R", "u+w", local_dir], check=False)
    except OSError:
      pass
    # The dev server is reached through an SSH tunnel to this machine's loopback (the emulator
    # gets there through `adb reverse`, which `bin/aether run android` sets up; the simulator
    # shares the Mac's network). The remote host itself is not reachable from an emulator, and
    # the harness permits cleartext only to loopback addresses.
    inject_network_config(local_dir, LOCAL_DEV_SERVER_HOST, DEV_SERVER_PORT)
    clean_host = host.split("@")[-1].strip()
    print(
        f"🔁 [Sync] Tunnel the dev server before running: "
        f"ssh -L {DEV_SERVER_PORT}:localhost:{DEV_SERVER_PORT} {clean_host}"
    )
    print(f"✨ [Sync Complete] Workspace is up to date!\n")

  else:
    print("🛠️  [Sync] Running in local_only mode (no remote sync needed).")
    print(f"✨ Workspace ready at: {config.get('local_project_dir', PROJECT_ROOT)}\n")


def handle_run(args):
  """Deploys and launches the client application on connected device or simulator."""
  config = load_config()
  raw_plat = (
      getattr(args, "target_platform", None)
      or getattr(args, "platform", None)
      or config.get("target_platform", "android")
  )
  platform = str(raw_plat)
  boot = bool(getattr(args, "boot", False))
  clean = bool(getattr(args, "clean", False))

  if platform == "web":
    print("🌐 [Run] Launching Aether Web Client & Development Gateway...")
    print("👉 Open http://127.0.0.1:8080/ in your browser.")
    try:
      import webbrowser
      webbrowser.open("http://127.0.0.1:8080/")
    except Exception:
      pass
    return

  local_dir = str(config.get("local_project_dir", PROJECT_ROOT))
  dev_env = get_developer_env(config)

  if platform == "android":
    print("📱 [Run] Deploying Android Client...")

    android_raw = config.get("android")
    android_cfg: dict[str, str] = android_raw if isinstance(android_raw, dict) else {}
    gradle_task = str(android_cfg.get("gradle_task", ":app:assembleDebug"))
    out_root = os.environ.get("AETHER_OUT_ROOT", os.path.join(local_dir, "bazel-bin"))
    harness_app_dir = os.path.join(out_root, "apps/aetherux/android/app")
    if os.path.exists(harness_app_dir):
      dev_env["AETHER_ANDROID_APP_DIR"] = harness_app_dir
      core_so = os.path.join(
          out_root, "client/core/android/libaether_client_core_shared.so"
      )
      staged_so = os.path.join(
          harness_app_dir,
          "src/main/jniLibs/arm64-v8a/libaether_client_core_shared.so",
      )
      if os.path.isfile(core_so):
        need_copy = not os.path.isfile(staged_so)
        if not need_copy:
          core_stat = os.stat(core_so)
          staged_stat = os.stat(staged_so)
          need_copy = (
              core_stat.st_size != staged_stat.st_size
              or core_stat.st_mtime > staged_stat.st_mtime
          )
        if need_copy:
          os.makedirs(os.path.dirname(staged_so), exist_ok=True)
          shutil.copy2(core_so, staged_so)
    print(f"⚙️  Building Android APK via ./gradlew {gradle_task}...")

    try:
      subprocess.run(["./gradlew", gradle_task], cwd=local_dir, env=dev_env, check=True)
    except Exception as e:
      print(f"⚠️ Gradle build failed: {e}")
      sys.exit(1)

    # Check active ADB devices
    res = subprocess.run(["adb", "devices"], stdout=subprocess.PIPE, text=True, env=dev_env, check=False)
    lines = res.stdout.splitlines()[1:] if res.returncode == 0 else []
    active_devices = [l.split()[0] for l in lines if l.strip() and "device" in l]

    if not active_devices:
      if boot:
        avd_res = subprocess.run(["emulator", "-list-avds"], stdout=subprocess.PIPE, text=True, env=dev_env, check=False)
        avds = [line.strip() for line in avd_res.stdout.splitlines() if line.strip() and not line.startswith("INFO")]
        avd_name = avds[0] if avds else "Pixel_6_API_33"
        print(f"🏁 Booting Android Emulator ({avd_name})...")
        subprocess.Popen(["emulator", "-avd", avd_name], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=dev_env)
        subprocess.run(["adb", "wait-for-device"], env=dev_env, check=True)
      else:
        print("❌ Error: No connected Android device or running emulator found.")
        print("👉 Please boot your emulator or pass --boot flag.")
        sys.exit(1)

    print("🔌 [Port Forwarding] Setting up adb reverse tcp:8080 tcp:8080...")
    try:
      subprocess.run(["adb", "reverse", "tcp:8080", "tcp:8080"], env=dev_env, check=False)
    except Exception:
      pass

    out_root = os.environ.get("AETHER_OUT_ROOT", os.path.join(local_dir, "bazel-bin"))
    pkg = str(android_cfg.get("adb_target_package", "dev.aetherux.app"))
    apk_candidates = [
        os.path.join(out_root, "apps/aetherux/android/app/build/outputs/apk/debug/app-debug.apk"),
        os.path.join(out_root, "apps/aetherux/android/app/build/outputs/apk/debug/aether_app-debug.apk"),
        os.path.join(local_dir, "apps/aetherux/android/app/build/outputs/apk/debug/app-debug.apk"),
        os.path.join(local_dir, "apps/aetherux/android/app/build/outputs/apk/debug/aether_app-debug.apk"),
        os.path.join(local_dir, "android/app/build/outputs/apk/debug/app-debug.apk"),
    ]
    apk_path = next((p for p in apk_candidates if os.path.exists(p)), apk_candidates[0])

    if clean:
      print("🧹 [Clean Run] Wiping existing installation from device...")
      subprocess.run(["adb", "uninstall", pkg], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=dev_env, check=False)

    print(f"💾 Installing APK ({os.path.basename(apk_path)}) onto device...")
    subprocess.run(["adb", "install", "-r", apk_path], env=dev_env, check=True)

    print("🎬 Launching MainActivity...")
    subprocess.run(
        [
            "adb",
            "shell",
            "am",
            "start",
            "-S",
            "-n",
            f"{pkg}/com.google.aetherux.app.MainActivity",
        ],
        env=dev_env,
        check=True,
    )
    print("✅ Android deployment complete!")

  elif platform == "ios":
    print("📱 [Run] Deploying iOS Simulator Client...")
    if sys.platform != "darwin":
      print("❌ Error: iOS execution requires macOS.")
      sys.exit(1)

    ios_raw = config.get("ios")
    ios_cfg: dict[str, str] = ios_raw if isinstance(ios_raw, dict) else {}
    sim_device = str(ios_cfg.get("simulator_device_name", "iPhone 15"))

    sim_status = subprocess.run(["xcrun", "simctl", "list", "devices", "booted"], stdout=subprocess.PIPE, text=True, check=False)
    if "booted" not in sim_status.stdout:
      if boot:
        print(f"🏁 Booting simulator: {sim_device}...")
        subprocess.run(["xcrun", "simctl", "boot", sim_device], check=True)
      else:
        print("❌ Error: No booted iOS Simulator detected.")
        print("👉 Please boot your simulator or pass --boot flag.")
        sys.exit(1)

    out_root = os.environ.get(
        "AETHER_OUT_ROOT", os.path.join(local_dir, "bazel-bin")
    )
    ios_candidates = [
        os.environ.get("AETHER_IOS_APP_DIR", ""),
        os.path.join(out_root, "apps/aetherux/ios"),
        os.path.join(local_dir, "apps/aetherux/ios"),
        os.path.join(out_root, "ios"),
        os.path.join(local_dir, "ios"),
    ]
    ios_harness_dir = next(
        (p for p in ios_candidates if p and os.path.exists(p)),
        ios_candidates[1],
    )
    if os.path.exists(ios_harness_dir):
      xcodeproj_candidates = sorted(
          os.path.join(ios_harness_dir, entry)
          for entry in os.listdir(ios_harness_dir)
          if entry.endswith(".xcodeproj")
          and os.path.isdir(os.path.join(ios_harness_dir, entry))
      )
      xcodeproj = (
          xcodeproj_candidates[0]
          if xcodeproj_candidates
          else os.path.join(ios_harness_dir, "AetherApp.xcodeproj")
      )
      scheme_name = os.path.basename(xcodeproj).removesuffix(".xcodeproj")
      if os.path.isdir(xcodeproj) and shutil.which("xcodebuild"):
        derived_data = os.path.join(ios_harness_dir, ".derivedData")
        print(f"⚙️  Building iOS app in {ios_harness_dir} via xcodebuild...")
        subprocess.run(
            [
                "xcodebuild",
                "-project",
                xcodeproj,
                "-scheme",
                scheme_name,
                "-configuration",
                "Debug",
                "-sdk",
                "iphonesimulator",
                "-derivedDataPath",
                derived_data,
                "CODE_SIGNING_ALLOWED=NO",
                "build",
            ],
            cwd=ios_harness_dir,
            check=True,
        )
        sim_app = os.path.join(
            derived_data,
            f"Build/Products/Debug-iphonesimulator/{scheme_name}.app",
        )
        if os.path.isdir(sim_app):
          bundle_id = str(ios_cfg.get("bundle_id", "dev.aetherux.app"))
          if clean:
            subprocess.run(
                ["xcrun", "simctl", "uninstall", "booted", bundle_id],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
          print(f"💾 Installing {scheme_name}.app onto booted iOS Simulator...")
          subprocess.run(
              ["xcrun", "simctl", "install", "booted", sim_app], check=True
          )
          print(f"🎬 Launching {bundle_id}...")
          subprocess.run(
              ["xcrun", "simctl", "launch", "booted", bundle_id], check=True
          )
        print("✅ iOS Simulator deployment complete!")
      else:
        print(f"⚙️  Building iOS SwiftUI harness in {ios_harness_dir}...")
        subprocess.run(["swift", "build"], cwd=ios_harness_dir, check=True)
        print("✅ iOS harness build complete!")

  elif platform == "macos":
    print("🖥️  [Run] Deploying macOS Desktop Client...")
    if sys.platform != "darwin":
      print("❌ Error: macOS desktop execution requires macOS.")
      sys.exit(1)

    out_root = os.environ.get(
        "AETHER_OUT_ROOT", os.path.join(local_dir, "bazel-bin")
    )
    macos_candidates = [
        os.environ.get("AETHER_MACOS_APP_DIR", ""),
        os.path.join(out_root, "apps/aetherux/macos"),
        os.path.join(local_dir, "apps/aetherux/macos"),
        os.path.join(out_root, "macos"),
        os.path.join(local_dir, "macos"),
    ]
    macos_harness_dir = next(
        (p for p in macos_candidates if p and os.path.exists(p)),
        macos_candidates[1],
    )
    if not os.path.exists(macos_harness_dir):
      print(
          f"❌ Error: macOS harness not staged at {macos_harness_dir}. Add"
          ' "macos" to "platforms" in aether_app_config.json and run'
          " `bin/aether build --platform=macos`."
      )
      sys.exit(1)

    print(f"⚙️  Building macOS SwiftUI harness in {macos_harness_dir}...")
    subprocess.run(["swift", "build"], cwd=macos_harness_dir, check=True)

    macos_exec_name = "AetherApp"
    pkg_swift = os.path.join(macos_harness_dir, "Package.swift")
    if os.path.isfile(pkg_swift):
      with open(pkg_swift, "r", encoding="utf-8") as f:
        m = re.search(r'\.executable\(\s*name:\s*"([^"]+)"', f.read())
        if m:
          macos_exec_name = m.group(1)

    app_bundle = os.path.join(
        macos_harness_dir, ".build", f"{macos_exec_name}.app"
    )
    contents_dir = os.path.join(app_bundle, "Contents")
    macos_bin_dir = os.path.join(contents_dir, "MacOS")
    res_dir = os.path.join(contents_dir, "Resources")
    os.makedirs(macos_bin_dir, exist_ok=True)
    os.makedirs(res_dir, exist_ok=True)

    bin_path_res = subprocess.run(
        ["swift", "build", "--show-bin-path"],
        cwd=macos_harness_dir,
        stdout=subprocess.PIPE,
        text=True,
        check=True,
    )
    built_exec = os.path.join(bin_path_res.stdout.strip(), macos_exec_name)
    if os.path.isfile(built_exec):
      shutil.copy2(built_exec, os.path.join(macos_bin_dir, macos_exec_name))
    plist_src = os.path.join(macos_harness_dir, "Info.plist")
    if os.path.isfile(plist_src):
      shutil.copy2(plist_src, os.path.join(contents_dir, "Info.plist"))
    staged_res = os.path.join(macos_harness_dir, "Resources")
    if os.path.isdir(staged_res):
      shutil.copytree(staged_res, res_dir, dirs_exist_ok=True)

    print(f"🎬 Launching {app_bundle}...")
    subprocess.run(["open", "-n", app_bundle], check=True)
    print("✅ macOS desktop app launched!")

  elif platform == "flutter":
    print("🐦 [Run] Deploying Flutter Client...")
    out_root = os.environ.get(
        "AETHER_OUT_ROOT", os.path.join(local_dir, "bazel-bin")
    )
    flutter_candidates = [
        os.environ.get("AETHER_FLUTTER_APP_DIR", ""),
        os.path.join(out_root, "apps/aetherux/flutter"),
        os.path.join(local_dir, "apps/aetherux/flutter"),
        os.path.join(out_root, "flutter"),
        os.path.join(local_dir, "flutter"),
    ]
    flutter_harness_dir = next(
        (p for p in flutter_candidates if p and os.path.exists(p)),
        flutter_candidates[1],
    )
    if not os.path.exists(flutter_harness_dir):
      print(
          f"❌ Error: Flutter harness not staged at {flutter_harness_dir}."
          " Stage it into AETHER_OUT_ROOT via"
          " `bin/aether build --platform=flutter`."
      )
      sys.exit(1)

    print(f"⚙️  Running Flutter harness in {flutter_harness_dir}...")
    subprocess.run(["flutter", "run"], cwd=flutter_harness_dir, check=True)
    print("✅ Flutter app launched!")


def main():
  parser = argparse.ArgumentParser(description="Aether Developer Synchronization and Execution Utility.")
  subparsers = parser.add_subparsers(dest="action", required=True)

  # Action: sync
  sync_parser = subparsers.add_parser("sync", help="Sync workspace files from remote host or verify local")
  sync_parser.add_argument(
      "target_platform",
      nargs="?",
      choices=["android", "ios", "macos", "flutter"],
      default=None,
      help="Target platform (android/ios/macos/flutter)",
  )
  sync_parser.add_argument(
      "--platform",
      choices=["android", "ios", "macos", "flutter"],
  )
  sync_parser.add_argument("--clean", action="store_true", help="Clean sync cache")

  # Action: run
  run_parser = subparsers.add_parser(
      "run", help="Run application on simulator, device, or desktop"
  )
  run_parser.add_argument(
      "target_platform",
      nargs="?",
      choices=[
          "android",
          "ios",
          "macos",
          "flutter",
          "web",
      ],
      default=None,
      help="Target platform (android/ios/macos/flutter/web)",
  )
  run_parser.add_argument(
      "--platform",
      choices=[
          "android",
          "ios",
          "macos",
          "flutter",
          "web",
      ],
  )
  run_parser.add_argument("--boot", action="store_true", help="Automatically boot emulator if not running")
  run_parser.add_argument("--clean", action="store_true", help="Clean reinstall on target device")

  args = parser.parse_args()

  if args.action == "sync":
    handle_sync(args)
  elif args.action == "run":
    handle_run(args)


if __name__ == "__main__":
  main()
