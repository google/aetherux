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

"""Aether Interactive Development Server Runner.

Provides a fluid, interactive foreground developer experience:
- Supervised lifecycle for aether_server.
- Single-key terminal shortcuts ([a], [i], [w], [s], [r], [c], [q]).
- Terminal ANSI QR code for mobile device pairing.
- Support for headless/CI runs via --background / --detach.
"""

import argparse
import json
import os
import select
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
import webbrowser

TOOLS_DIR = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.environ.get("AETHER_ROOT", os.path.abspath(os.path.join(TOOLS_DIR, "..")))

if TOOLS_DIR not in sys.path:
  sys.path.insert(0, TOOLS_DIR)
import build_common  # pytype: disable=import-error
import urllib.parse

# What the terminal QR code encodes (`AETHER_QR_FORMAT`):
# - `lan` (the default): the dev server's own URL. The phone's camera opens the app's web build
#   in the browser; AetherUX's in-app scanner opens it natively.
# - `app`: an AetherUX open link, `https://aetherux.dev/open#url=<server URL>&t=<server id>`.
#   The camera opens AetherUX directly when it is installed, or a page with the store links
#   otherwise, once https://aetherux.dev serves `/.well-known/assetlinks.json`,
#   `/.well-known/apple-app-site-association` and `/open` (tools/aetherux_dev_site/). The
#   in-app scanner opens it either way. The server details ride in the `#` fragment, which a
#   browser never sends to aetherux.dev.
QR_FORMAT_ENV = "AETHER_QR_FORMAT"
OPEN_LINK_BASE = "https://aetherux.dev/open"


def qr_code_target(
    server_url: str, server_id: str | None, qr_format: str
) -> str:
  """The URL the terminal QR code encodes for `server_url` (see `QR_FORMAT_ENV`).

  `server_id` is the dev server's identity (`pairing_token`); when present it is
  carried as
  `_aether_token` (lan) or `t` (app), so the host binds the origin to this
  server.
  """
  if qr_format.strip().lower() == "app":
    target = f"{OPEN_LINK_BASE}#url={urllib.parse.quote(server_url, safe='')}"
    if server_id:
      target += f"&t={urllib.parse.quote(server_id, safe='')}"
    return target
  if not server_id:
    return server_url
  sep = "&" if "?" in server_url else "?"
  return (
      f"{server_url}{sep}_aether_token={urllib.parse.quote(server_id, safe='')}"
  )


try:
  from terminal_qr import QRCode  # pytype: disable=import-error
except Exception:
  QRCode = None


def find_bazel_root(project_root: str) -> str | None:
  curr = project_root
  while curr and curr != "/":
    if os.path.isfile(os.path.join(curr, "WORKSPACE")) or os.path.isfile(
        os.path.join(curr, "MODULE.bazel")
    ):
      return curr
    parent = os.path.dirname(curr)
    if parent == curr:
      break
    curr = parent
  return None


def _is_runnable_host_binary(path: str) -> bool:
  """Returns whether `path` is an executable binary matching the host OS."""
  if not (path and os.path.isfile(path) and os.access(path, os.X_OK)):
    return False
  try:
    with open(path, "rb") as f:
      magic = f.read(4)
    if sys.platform == "darwin" and magic == b"\x7fELF":
      return False
    if sys.platform.startswith("linux") and magic in (
        b"\xcf\xfa\xed\xfe",
        b"\xfe\xed\xfa\xcf",
        b"\xca\xfe\xba\xbe",
    ):
      return False
  except OSError:
    return False
  return True


def find_server_binary(project_root: str, mode: str = "debug") -> str | None:
  if "AETHER_HOME" in os.environ:
    env_cand = os.path.join(os.environ["AETHER_HOME"], "bin", "aether_server")
    if _is_runnable_host_binary(env_cand):
      return env_cand
  tools_dir = os.path.dirname(os.path.abspath(__file__))
  sibling_bin = os.path.abspath(
      os.path.join(tools_dir, "..", "..", "bin", "aether_server")
  )
  if _is_runnable_host_binary(sibling_bin):
    return sibling_bin
  which_bin = shutil.which("aether_server")
  if which_bin and _is_runnable_host_binary(which_bin):
    return which_bin

  out_root = os.environ.get(
      "AETHER_OUT_ROOT", os.path.join(project_root, "bazel-bin")
  )
  candidates = []
  if sys.platform == "darwin":
    candidates.append(
        os.path.join(out_root, "server", "aether_server.darwin_arm64")
    )
  candidates.extend([
      os.path.join(out_root, "server", "aether_server"),
      os.path.join(project_root, "lib", "server", "aether_server"),
      os.path.join(project_root, "bin", "aether_server"),
      os.path.join(project_root, "server", "aether_server"),
  ])
  ws_root = find_bazel_root(project_root)
  if ws_root:
    rel_path = os.path.relpath(project_root, ws_root)
    candidates.append(
        os.path.join(ws_root, "bazel-bin", rel_path, "server", "aether_server")
    )
  for c in candidates:
    if _is_runnable_host_binary(c):
      return c
  return None


def find_bundler_binary(project_root: str) -> str | None:
  """Finds aether_bundler: $AETHER_BUNDLER_BIN, beside bin/aether, or the build output tree."""
  env_bin = os.environ.get("AETHER_BUNDLER_BIN")
  if env_bin and _is_runnable_host_binary(env_bin):
    return env_bin
  out_root = os.environ.get(
      "AETHER_OUT_ROOT", os.path.join(project_root, "bazel-bin")
  )
  candidates = []
  if sys.platform == "darwin":
    candidates.append(
        os.path.join(out_root, "tools", "aether_bundler.darwin_arm64")
    )
  home = os.environ.get("AETHER_HOME", project_root)
  candidates.extend([
      os.path.join(home, "bin", "aether_bundler"),
      os.path.join(out_root, "tools", "aether_bundler"),
      os.path.join(project_root, "tools", "aether_bundler"),
  ])
  for c in candidates:
    if _is_runnable_host_binary(c):
      return c
  return shutil.which("aether_bundler")


def find_kt_compiler_binary(project_root: str) -> str | None:
  candidates = [
      os.path.join(project_root, "compilers", "compose", "kotlin_compiler"),
  ]
  for c in candidates:
    if os.path.exists(c):
      return c
  return None


def get_lan_ip() -> str:
  try:
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.connect(("8.8.8.8", 80))
    ip = s.getsockname()[0]
    s.close()
    return ip
  except Exception:
    return "127.0.0.1"


def is_port_in_use(host: str, port: int) -> bool:
  with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
    s.settimeout(0.3)
    try:
      return s.connect_ex((host, port)) == 0
    except Exception:
      return False


def wait_for_server_ready(host: str, port: int, timeout_sec: float = 8.0) -> bool:
  start = time.time()
  test_url = f"http://{host}:{port}/healthz"
  while time.time() - start < timeout_sec:
    try:
      req = urllib.request.Request(test_url, headers={"User-Agent": "AetherDevRunner"})
      with urllib.request.urlopen(req, timeout=0.5) as resp:
        if resp.status in (200, 204, 302, 307):
          return True
    except Exception:
      pass
    time.sleep(0.15)
  return False


def get_keystroke(timeout: float = 0.2) -> str | None:
  """Reads a single keypress from stdin in cbreak mode without blocking Ctrl+C."""
  if not sys.stdin.isatty():
    time.sleep(timeout)
    return None
  try:
    import termios
    import tty
  except ImportError:
    time.sleep(timeout)
    return None

  fd = sys.stdin.fileno()
  old_settings = termios.tcgetattr(fd)
  try:
    tty.setcbreak(fd)
    rlist, _, _ = select.select([sys.stdin], [], [], timeout)
    if rlist:
      return sys.stdin.read(1)
    return None
  finally:
    termios.tcsetattr(fd, termios.TCSADRAIN, old_settings)


class DevRunner:
  """Supervises the development server and user interaction loop."""

  def __init__(
      self,
      project_root: str,
      app_target: str | None = None,
      port: int | None = None,
      host: str | None = None,
      force_kt: str | None = None,
      profile: str = "development",
      background: bool = False,
  ):
    self.project_root = project_root
    self.app_target = app_target

    # Load app config
    self.app_config, self.app_root, self.app_folder, self.config_path = build_common.get_app_info(project_root, app_target)
    self.app_dir = self.app_folder
    self.app_name = self.app_config.get("name", os.path.basename(self.app_dir))

    srv_node = self.app_config.get("server", {})
    server_cfg_host = srv_node.get("host", "127.0.0.1")
    server_cfg_port = srv_node.get("port", 8080)

    self.server_port = port or server_cfg_port
    self.bind_host = host or server_cfg_host
    self.server_host = "127.0.0.1" if self.bind_host in ("0.0.0.0", "") else self.bind_host
    self.force_kt = force_kt  # "true", "false", or None
    self.profile = profile
    self.background = background
    self.server_proc: subprocess.Popen | None = None
    self.running = False
    self.connected_clients: dict[str, dict] = {}
    self.last_client_poll_time = 0.0
    scratch_dir = os.path.join(project_root, ".aether") if os.path.exists(os.path.join(project_root, "aether_app_config.json")) else os.path.join(project_root, "scratch")
    self.log_file = os.path.join(scratch_dir, "server_run.log")

    # Determine Kotlin Compiler opt-in
    if self.force_kt == "true":
      self.kt_enabled = True
    elif self.force_kt == "false":
      self.kt_enabled = False
    else:
      self.kt_enabled = build_common.is_kotlin_compiler_enabled(project_root, self.app_dir)

  def _get_dist_dir(self) -> str:
    out_root = os.environ.get(
        "AETHER_OUT_ROOT", os.path.join(self.project_root, "bazel-bin")
    )
    if (
        not os.path.exists(out_root)
        and not os.path.islink(out_root)
        and os.access(os.path.dirname(out_root), os.W_OK)
    ):
      try:
        os.makedirs(out_root, exist_ok=True)
      except Exception:
        pass
    rel_dist = (
        os.path.join(self.app_dir, "dist")
        if (self.app_dir and self.app_dir != ".")
        else "dist"
    )
    candidate = os.path.join(out_root, rel_dist)
    if os.access(out_root, os.W_OK) or os.access(
        os.path.dirname(candidate), os.W_OK
    ):
      return candidate
    user = os.environ.get("USER", "aether")
    staging_dist = os.path.join(
        os.environ.get("TMPDIR", "/tmp"), f"aether-out-{user}", rel_dist
    )
    os.makedirs(staging_dist, exist_ok=True)
    return staging_dist

  def compile_scripts(self) -> None:
    tools_dir = os.environ.get("AETHER_TOOLS_DIR") or os.path.join(self.project_root, "tools")
    build_app_py = os.path.join(tools_dir, "build_app.py")
    if os.path.exists(build_app_py):
      try:
        subprocess.run(
            [
                sys.executable,
                build_app_py,
                "--scripts-only",
                "--app",
                self.app_dir,
                "--dist",
                self._get_dist_dir(),
            ],
            cwd=self.project_root,
            check=False,
            stdout=subprocess.DEVNULL,
        )
      except Exception:
        pass

  def _runtime_manifest(self) -> str:
    return os.path.join(
        self._get_dist_dir(), "_aether", "scripts", "runtime.json"
    )

  def _runtime_is_current(self) -> bool:
    """Whether dist has a development runtime newer than the app config."""
    manifest = self._runtime_manifest()
    try:
      with open(manifest, "r", encoding="utf-8") as f:
        mode = json.load(f).get("mode")
      built_at = os.path.getmtime(manifest)
    except (OSError, ValueError):
      return False
    config_at = os.path.getmtime(self.config_path) if self.config_path else 0
    return mode == "development" and built_at >= config_at

  def build_runtime(self, force: bool = False) -> bool:
    """Builds the app's development web runtime into dist.

    Runs `aether_bundler --runtime-only`. Every app ships its own runtime,
    built from its aether_app_config.json; the server refuses to serve an app
    without one. Development builds carry the Aether Studio integration (sse).

    Args:
      force: Rebuild even when dist already has a current development runtime.

    Returns:
      Whether dist has the app's development runtime.
    """
    if not force and self._runtime_is_current():
      return True
    bundler = find_bundler_binary(self.project_root)
    if not bundler:
      print(
          "❌ [Dev Server] Could not find 'aether_bundler' to build the app's"
          " web runtime."
      )
      print("   Build it first (bin/aether setup), or set $AETHER_BUNDLER_BIN.")
      return False
    src_rel = self.app_config.get("src", "src").removeprefix("./") or "src"
    src = os.path.join(self.app_root, src_rel)
    cmd = [
        bundler, "--runtime-only", "--src", src, "--dist", self._get_dist_dir()
    ]
    env = dict(os.environ, AETHER_MODE="development")
    env.pop("AETHER_PROD", None)
    env.pop("AETHER_RELEASE", None)
    proc = subprocess.run(
        cmd,
        cwd=self.project_root,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
      print("❌ [Dev Server] Could not build the app's web runtime:")
      print((proc.stderr or proc.stdout).rstrip())
      return False
    for line in proc.stdout.splitlines():
      if "Web runtime" in line or line.startswith("   + "):
        print(line)
    return True

  def start_server(self) -> bool:
    server_bin = find_server_binary(self.project_root, mode="debug")
    if not server_bin:
      print("❌ [Dev Server Error] Could not find 'aether_server' binary.")
      print("   Please build it first using bazel build //server:aether_server")
      return False

    scratch_dir = os.path.dirname(self.log_file)
    os.makedirs(scratch_dir, exist_ok=True)
    server_log = open(self.log_file, "a", encoding="utf-8")

    cmd = [
        server_bin,
        "--project-root",
        self.project_root,
        "--dist",
        self._get_dist_dir(),
        "--mode",
        self.profile,
        "--host",
        self.bind_host,
        "--port",
        str(self.server_port),
    ]
    if self.config_path and os.path.exists(self.config_path):
      cmd.extend(["--app-config", self.config_path])

    env = os.environ.copy()
    env["AETHER_ROOT"] = self.project_root

    # Stop any conflicting server process recording in server.pid
    pid_file = os.path.join(self.project_root, "server.pid")
    if os.path.exists(pid_file):
      try:
        with open(pid_file, "r") as pf:
          old_pid = int(pf.read().strip())
        os.kill(old_pid, signal.SIGTERM)
        time.sleep(0.3)
      except Exception:
        pass

    try:
      self.server_proc = subprocess.Popen(
          cmd,
          cwd=self.project_root,
          env=env,
          stdin=subprocess.DEVNULL,
          stdout=server_log,
          stderr=subprocess.STDOUT,
          start_new_session=True,
      )
      try:
        with open(pid_file, "w", encoding="utf-8") as pf:
          pf.write(str(self.server_proc.pid))
      except Exception:
        pass
      return True
    except Exception as e:
      print(f"❌ Failed to start server process: {e}")
      return False

  def stop(self) -> None:
    """Terminates child processes and removes PID file."""
    if self.server_proc:
      try:
        self.server_proc.terminate()
        self.server_proc.wait(timeout=1.5)
      except Exception:
        try:
          self.server_proc.kill()
        except Exception:
          pass
      self.server_proc = None

    pid_file = os.path.join(self.project_root, "server.pid")
    if os.path.exists(pid_file):
      try:
        os.remove(pid_file)
      except Exception:
        pass

  def fetch_connected_clients(self) -> dict | None:
    url = f"http://{self.server_host}:{self.server_port}/_aether/api/dev/clients"
    try:
      req = urllib.request.Request(url, headers={"User-Agent": "AetherDevRunner"})
      with urllib.request.urlopen(req, timeout=0.8) as resp:
        if resp.status == 200:
          return json.loads(resp.read().decode("utf-8"))
    except Exception:
      pass
    return None

  def poll_connected_clients(self) -> None:
    now = time.time()
    if now - self.last_client_poll_time < 1.0:
      return
    self.last_client_poll_time = now

    data = self.fetch_connected_clients()
    if data:
      current_clients = {c["id"]: c for c in data.get("clients", [])}
      self._handle_client_deltas(current_clients, data.get("total_clients", 0))

  def _handle_client_deltas(self, current: dict[str, dict], total: int) -> None:
    # 1. Detect newly connected clients
    for cid, cinfo in current.items():
      if cid not in self.connected_clients:
        t_str = time.strftime("%H:%M:%S")
        dev = cinfo.get("device_name") or cinfo.get("platform", "device")
        plat = cinfo.get("platform", "unknown").capitalize()
        transport = cinfo.get("transport", "sse")
        transport_badge = "\033[33m[Polling (Proxy)]\033[0m" if transport == "polling" else "\033[36m[SSE]\033[0m"
        route = cinfo.get("route", "/")
        print(
            f"\n  \033[32m[ {t_str} ]\033[0m 📱 \033[1mClient connected:\033[0m {plat} ({dev}) {transport_badge} at \033[36m{route}\033[0m • \033[1m{total}\033[0m active"
        )

    # 2. Detect disconnected clients
    for cid, cinfo in self.connected_clients.items():
      if cid not in current:
        t_str = time.strftime("%H:%M:%S")
        dev = cinfo.get("device_name") or cinfo.get("platform", "device")
        plat = cinfo.get("platform", "unknown").capitalize()
        print(
            f"\n  \033[90m[ {t_str} ]\033[0m ⚪ \033[2mClient disconnected:\033[0m {plat} ({dev}) • \033[1m{total}\033[0m active"
        )

    self.connected_clients = current

  def _format_clients_summary(self) -> str:
    if not self.connected_clients:
      return "\033[90m0 connected - scan QR above or press [a]/[i]/[w]\033[0m"

    counts: dict[str, int] = {}
    for c in self.connected_clients.values():
      plat = c.get("platform", "other").capitalize()
      trans = "Polling" if c.get("transport") == "polling" else "SSE"
      key = f"{plat} [{trans}]"
      counts[key] = counts.get(key, 0) + 1

    detail = ", ".join(f"{v} {k}" for k, v in counts.items())
    count = len(self.connected_clients)
    return f"\033[32m\033[1m{count} connected\033[0m ({detail})"

  def print_connected_devices(self) -> None:
    data = self.fetch_connected_clients()
    if data:
      self.connected_clients = {c["id"]: c for c in data.get("clients", [])}

    if not self.connected_clients:
      print("\n  📱 \033[1mConnected Devices (0 active):\033[0m")
      print("     No client devices currently connected.")
      print("     ➜ Scan QR code with Android/iOS device, or press [w] for Web / [s] for Studio.\n")
      return

    print(f"\n  📱 \033[1mConnected Devices ({len(self.connected_clients)} active):\033[0m")
    for idx, (cid, c) in enumerate(self.connected_clients.items(), 1):
      plat = c.get("platform", "").capitalize()
      dev = c.get("device_name", "Unknown")
      trans = "Polling (Proxy)" if c.get("transport") == "polling" else "SSE (Stream)"
      addr = c.get("remote_addr", "").split(":")[0]
      route = c.get("route", "/")
      uptime = c.get("uptime_seconds", 0)
      m, s = divmod(uptime, 60)
      uptime_str = f"{m}m {s}s" if m > 0 else f"{s}s"
      print(f"     {idx}. \033[1m{plat:<8}\033[0m {dev:<20} \033[33m{trans:<16}\033[0m \033[36m{route:<10}\033[0m {addr:<15} ({uptime_str})")
    print()

  def trigger_reload(self) -> bool:
    count = len(self.connected_clients)
    if count == 0:
      print("🔄 Broadcasting hot reload to all connected clients...")
    else:
      summary = self._format_clients_summary()
      print(f"🔄 Broadcasting hot reload across {count} connected client{'s' if count != 1 else ''} ({summary})...")
    url = f"http://{self.server_host}:{self.server_port}/_aether/api/v1/reload"
    try:
      req = urllib.request.Request(
          url,
          data=b"{}",
          headers={"Content-Type": "application/json", "User-Agent": "AetherDevRunner"},
          method="POST",
      )
      with urllib.request.urlopen(req, timeout=2.0) as resp:
        return resp.status == 200
    except Exception as e:
      # Fallback to cache clear route
      try:
        url_clear = f"http://{self.server_host}:{self.server_port}/_aether/api/dev/cache/clear"
        req = urllib.request.Request(url_clear, data=b"{}", headers={"Content-Type": "application/json"}, method="POST")
        with urllib.request.urlopen(req, timeout=2.0) as resp:
          return resp.status == 200
      except Exception:
        return False

  def print_banner(self) -> None:
    data = self.fetch_connected_clients()
    if data:
      self.connected_clients = {c["id"]: c for c in data.get("clients", [])}

    lan_ip = get_lan_ip()
    local_url = f"http://{self.server_host}:{self.server_port}/"
    net_url = f"http://{lan_ip}:{self.server_port}/"
    studio_url = f"http://{self.server_host}:{self.server_port}/_aether"

    print("\n  ⚡ Aether Dev Server is live!\n")
    print(f"  ➜  Local App:     {local_url}")
    if lan_ip != "127.0.0.1" and lan_ip != self.server_host:
      print(f"  ➜  Network App:   {net_url}")
    print(f"  ➜  Aether Studio: {studio_url}\n")

    # Render ANSI QR Code
    if QRCode:
      server_url = net_url if lan_ip != "127.0.0.1" else local_url
      pairing_token = (
          (data or {}).get("pairing_token") if isinstance(data, dict) else None
      )
      qr_target = qr_code_target(
          server_url, pairing_token, os.environ.get(QR_FORMAT_ENV, "")
      )
      if os.environ.get(QR_FORMAT_ENV, "").strip().lower() == "app":
        print("  📱 Scan with your camera or AetherUX to open it in AetherUX:")
      else:
        print(
            "  📱 Scan with AetherUX to open it (your camera opens the web"
            " build):"
        )
      try:
        qr = QRCode(qr_target, ec_level="M")
        print(qr.render_terminal())
        print()
      except Exception:
        pass

    dialect_desc = (
        "Kotlin Compose + JSX (in-process Rust, zero JVM)"
        if self.kt_enabled
        else "JSX / TSX (in-process Rust, zero JVM)"
    )
    clients_summary = self._format_clients_summary()
    print(f"  Target:     {self.app_dir} ({dialect_desc})")
    print(f"  Hot Reload: Enabled ({clients_summary})\n")
    print("  Shortcuts:")
    print("    [a]  Run Android app on device / emulator")
    print("    [i]  Run iOS app in simulator")
    print("    [m]  Run macOS desktop app")
    print("    [w]  Open web application in browser")
    print("    [s]  Open Aether Studio workbench")
    print("    [d]  List currently connected client devices")
    print("    [r]  Trigger hot reload across all connected clients")
    print("    [c]  Clear console screen")
    print("    [q]  Quit and shut down server\n")

  def run(self) -> int:
    self.compile_scripts()
    if not self.build_runtime():
      return 1
    config_mtime = os.path.getmtime(self.config_path) if self.config_path else 0

    if not self.start_server():
      return 1

    ready = wait_for_server_ready(self.server_host, self.server_port, timeout_sec=6.0)
    if not ready:
      print(f"⚠️  Server process started, but http://{self.server_host}:{self.server_port}/healthz did not respond within 6s.")
      print(f"    Check logs in: {self.log_file}")

    if self.background or not (sys.stdin.isatty() and sys.stdout.isatty()):
      lan_ip = get_lan_ip()
      print("\n  ⚡ Aether Dev Server started in background.")
      print(f"  ➜  Local App:     http://{self.server_host}:{self.server_port}/")
      if lan_ip != "127.0.0.1" and lan_ip != self.server_host:
        print(f"  ➜  Network App:   http://{lan_ip}:{self.server_port}/")
      print(f"  ➜  Aether Studio: http://{self.server_host}:{self.server_port}/_aether")
      print(f"  Target: {self.app_dir}")
      print(f"  Server PID: {self.server_proc.pid if self.server_proc else 'unknown'}\n")
      return 0

    self.print_banner()
    self.running = True

    def handle_sigint(sig, frame):
      self.running = False

    signal.signal(signal.SIGINT, handle_sigint)
    signal.signal(signal.SIGTERM, handle_sigint)

    while self.running:
      # Check if server process crashed
      if self.server_proc and self.server_proc.poll() is not None:
        print(f"\n❌ Aether Server process terminated unexpectedly (exit code {self.server_proc.poll()}).")
        print(f"   Inspect logs: cat {self.log_file}")
        self.stop()
        return 1

      self.poll_connected_clients()

      # A changed aether_app_config.json may change the app's plugins: rebuild
      # its runtime (the server picks up runtime.json) and reload the clients.
      if self.config_path and os.path.exists(self.config_path):
        mtime = os.path.getmtime(self.config_path)
        if mtime != config_mtime:
          config_mtime = mtime
          print(
              "🔧 aether_app_config.json changed: rebuilding the app's web"
              " runtime..."
          )
          if self.build_runtime(force=True):
            self.trigger_reload()

      key = get_keystroke(timeout=0.2)
      if not key:
        continue

      key_lower = key.lower()

      if key_lower == "q":
        print("\n🛑 Shutting down Aether development server...")
        self.running = False
        break

      elif key_lower == "d":
        self.print_connected_devices()

      elif key_lower == "w":
        web_url = f"http://{self.server_host}:{self.server_port}/"
        print(f"🌐 Opening web application ({web_url})...")
        try:
          webbrowser.open(web_url)
        except Exception as e:
          print(f"   ⚠️ Failed to open browser: {e}")

      elif key_lower == "s":
        studio_url = f"http://{self.server_host}:{self.server_port}/_aether"
        print(f"🎨 Opening Aether Studio workbench ({studio_url})...")
        try:
          webbrowser.open(studio_url)
        except Exception as e:
          print(f"   ⚠️ Failed to open browser: {e}")

      elif key_lower == "r":
        print("🔄 Broadcasting hot reload to all connected clients...")
        ok = self.trigger_reload()
        if ok:
          print("   ✓ Hot reload signal dispatched.")
        else:
          print("   ⚠️ Server did not confirm reload (check if server is healthy).")

      elif key_lower == "c":
        sys.stdout.write("\033[2J\033[H")
        sys.stdout.flush()
        self.print_banner()

      elif key_lower == "a":
        print("📱 [Android] Launching application on connected Android device / emulator...")
        def run_android():
          try:
            cmd = [sys.executable, os.path.join(self.project_root, "tools", "developer_sync.py"), "run", "android"]
            subprocess.run(cmd, cwd=self.project_root, check=False)
          except Exception as ex:
            print(f"   ⚠️ Android launch error: {ex}")
        threading.Thread(target=run_android, daemon=True).start()

      elif key_lower == "i":
        print("📱 [iOS] Launching application on iOS Simulator...")
        def run_ios():
          try:
            cmd = [sys.executable, os.path.join(self.project_root, "tools", "developer_sync.py"), "run", "ios"]
            subprocess.run(cmd, cwd=self.project_root, check=False)
          except Exception as ex:
            print(f"   ⚠️ iOS launch error: {ex}")
        threading.Thread(target=run_ios, daemon=True).start()

      elif key_lower == "m":
        print("🖥️  [macOS] Launching macOS desktop application...")

        def run_macos():
          try:
            cmd = [
                sys.executable,
                os.path.join(self.project_root, "tools", "developer_sync.py"),
                "run",
                "macos",
            ]
            subprocess.run(cmd, cwd=self.project_root, check=False)
          except OSError as ex:
            print(f"   ⚠️ macOS launch error: {ex}")

        threading.Thread(target=run_macos, daemon=True).start()

    self.stop()
    print("✨ Goodbye!\n")
    return 0


def main():
  parser = argparse.ArgumentParser(
      description="Interactive Aether development server runner."
  )
  parser.add_argument("app", nargs="?", default=None, help="Target application path or name")
  parser.add_argument("--app", dest="app_flag", default=None, help="Target application path or name")
  parser.add_argument("--port", type=int, default=8080, help="Port to bind server (default: 8080)")
  parser.add_argument("--host", default="127.0.0.1", help="Host address to bind server")
  parser.add_argument(
      "--background",
      "-d",
      "--detach",
      dest="background",
      action="store_true",
      help="Run server in background daemon mode and return immediately",
  )
  parser.add_argument(
      "--kotlin",
      dest="kotlin",
      action="store_true",
      default=False,
      help="Force start Kotlin Compiler Daemon",
  )
  parser.add_argument(
      "--no-kotlin",
      dest="no_kotlin",
      action="store_true",
      default=False,
      help="Opt out of Kotlin Compiler Daemon",
  )
  parser.add_argument(
      "--profile",
      default="development",
      choices=["development", "production"],
      help="Server serving profile",
  )

  args = parser.parse_args()
  target = args.app_flag or args.app

  force_kt = None
  if args.kotlin:
    force_kt = "true"
  elif args.no_kotlin:
    force_kt = "false"

  runner = DevRunner(
      project_root=PROJECT_ROOT,
      app_target=target,
      port=args.port,
      host=args.host,
      force_kt=force_kt,
      profile=args.profile,
      background=args.background,
  )
  sys.exit(runner.run())


if __name__ == "__main__":
  main()
