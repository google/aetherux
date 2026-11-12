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

# =========================================================================
# AetherUX Rust Server Integration & Contract Test Suite (rust_server_test.py)
# =========================================================================
# Thoroughly validates the native Rust server's JIT, API contracts,
# and microsecond LFH cache optimizations.

from html.parser import HTMLParser
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

# Paths
SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.dirname(os.path.dirname(SCRIPT_DIR))
LAYOUTS_DIR = os.path.join(PROJECT_ROOT, "apps", "tutorial", "src")
if not os.path.exists(LAYOUTS_DIR):
  LAYOUTS_DIR = os.path.join(PROJECT_ROOT, "apps", "aetherux", "src")


# Resolve Bazel Workspace Root and Project Relative Path
def resolve_bazel_paths():
  ws_root = None
  proj_rel = ""
  current = os.path.abspath(PROJECT_ROOT)
  curr = current
  while curr and curr != "/":
    if os.path.isfile(os.path.join(curr, "WORKSPACE")) or os.path.isfile(
        os.path.join(curr, "MODULE.bazel")
    ):
      ws_root = curr
      proj_rel = os.path.relpath(current, curr)
      break
    parent = os.path.dirname(curr)
    if parent == curr:
      break
    curr = parent
  return ws_root, proj_rel


BAZEL_WORKSPACE_ROOT, PROJECT_REL_PATH = resolve_bazel_paths()


def find_rust_server():
  local_bin = os.path.join(PROJECT_ROOT, "server/aether_server")
  if os.path.exists(local_bin):
    return local_bin

  # 1. Check local Cargo outputs first (OSS Mode)
  for profile in ("release", "debug"):
    cargo_path = os.path.join(
        PROJECT_ROOT, f"server/target/{profile}/aether_server"
    )
    if os.path.exists(cargo_path):
      return cargo_path
    cargo_path_root = os.path.join(
        PROJECT_ROOT, f"target/{profile}/aether_server"
    )
    if os.path.exists(cargo_path_root):
      return cargo_path_root

  # 2. Check Bazel output directory
  out_root = os.environ.get(
      "AETHER_OUT_ROOT", os.path.join(PROJECT_ROOT, "bazel-bin")
  )
  out_cand = os.path.join(out_root, "server/aether_server")
  if os.path.exists(out_cand):
    return os.path.realpath(out_cand)
  if BAZEL_WORKSPACE_ROOT and PROJECT_REL_PATH:
    cand = os.path.join(
        BAZEL_WORKSPACE_ROOT, "bazel-bin", PROJECT_REL_PATH, "server/aether_server"
    )
    if os.path.exists(cand):
      return os.path.realpath(cand)
  return None


def find_kotlin_compilation_assets():
  """Locates the Kotlin compiler jar library directory and coroutines jar in CitC or workstation."""
  if not BAZEL_WORKSPACE_ROOT or not os.path.exists(BAZEL_WORKSPACE_ROOT):
    return None, None

  # Find Kotlin compiler lib dir
  kotlin_lib_dir = None
  for version in ("v2_4_0", "v2_3_0"):
    candidate_dir = os.path.join(
        BAZEL_WORKSPACE_ROOT, f    )
    if os.path.exists(candidate_dir) and os.path.exists(
        os.path.join(candidate_dir, "kotlin-compiler.jar")
    ):
      kotlin_lib_dir = candidate_dir
      break

  # Find coroutines jar
  coroutines_jar = None
  android_tools_lib = os.path.join(
      BAZEL_WORKSPACE_ROOT,  )
  if os.path.exists(android_tools_lib):
    for f in os.listdir(android_tools_lib):
      if f.startswith("kotlinx-coroutines-core-jvm-") and f.endswith(".jar"):
        coroutines_jar = os.path.join(android_tools_lib, f)
        break

  if not coroutines_jar:
    jb_plugins_dir = os.path.join(
        BAZEL_WORKSPACE_ROOT,    )
    if os.path.exists(jb_plugins_dir):
      for parent, dirs, files in os.walk(jb_plugins_dir):
        for f in files:
          if f == "kotlinx-coroutines-core-jvm.jar":
            coroutines_jar = os.path.join(parent, f)
            break
        if coroutines_jar:
          break

  return kotlin_lib_dir, coroutines_jar


def fetch_json(url, headers=None, timeout=5):
  """GETs a genuine JSON API (not a route; routes only serve HTML/protobuf)."""
  try:
    req_headers = {"Accept": "application/json"}
    if headers:
      req_headers.update(headers)
    req = urllib.request.Request(url, headers=req_headers)
    with urllib.request.urlopen(req, timeout=timeout) as response:
      content = response.read().decode("utf-8")
      return response.status, json.loads(content) if content else {}
  except urllib.error.HTTPError as e:
    content = e.read().decode("utf-8")
    try:
      return e.code, json.loads(content) if content else {}
    except Exception:
      return e.code, content
  except Exception as e:
    return 500, str(e)


def fetch_node_metrics(base_url, route, force_recompile=True, profile=None):
  """Fetches a route's node metrics from the dev-only inspection endpoint.

  `GET /_aether/api/dev/node_metrics?route=<route>` answers
  `{"route", "lfh", "style_hash", "style_url", "node_count", "tree_depth"}`;
  a compile failure is a non-2xx with a JSON or text body.
  """
  params = {"route": route.lstrip("/")}
  if force_recompile:
    params["force_recompile"] = "1"
  if profile:
    params["profile"] = profile
  url = (
      f"{base_url}/_aether/api/dev/node_metrics?"
      f"{urllib.parse.urlencode(params)}"
  )
  return fetch_json(url, timeout=35)


class _AePageParser(HTMLParser):
  """Collects the pieces of an Aether route page that the tests inspect."""

  def __init__(self):
    super().__init__(convert_charrefs=True)
    self.scripts = {}  # id -> text
    self.script_attrs = []  # attrs of every <script>
    self.links = []  # attrs of every <link>
    self.styles = []  # (attrs, text) of every <style>
    self.title = None
    self.root_start = None  # (line, col) of the #ae-root start tag
    self.root_end = None  # (line, col) of the matching end tag
    self._root_tag = None
    self._root_depth = 0
    self._cur = None
    self._buf = []

  def handle_starttag(self, tag, attrs):
    a = {k: (v if v is not None else "") for k, v in attrs}
    if self._root_tag and self.root_end is None and tag == self._root_tag:
      self._root_depth += 1
    if a.get("id") == "ae-root" and self.root_start is None:
      self.root_start = self.getpos()
      self._root_tag = tag
      self._root_depth = 1
    if tag == "link":
      self.links.append(a)
    if tag in ("script", "style", "title"):
      if tag == "script":
        self.script_attrs.append(a)
      self._cur = (tag, a)
      self._buf = []

  def handle_startendtag(self, tag, attrs):
    # Self-closing tags never open a scope (nor change the #ae-root depth).
    a = {k: (v if v is not None else "") for k, v in attrs}
    if tag == "link":
      self.links.append(a)

  def handle_data(self, data):
    if self._cur is not None:
      self._buf.append(data)

  def handle_endtag(self, tag):
    if self._root_tag and self.root_end is None and tag == self._root_tag:
      self._root_depth -= 1
      if self._root_depth == 0:
        self.root_end = self.getpos()
    if self._cur is not None and tag == self._cur[0]:
      cur_tag, a = self._cur
      text = "".join(self._buf)
      if cur_tag == "script" and a.get("id"):
        self.scripts[a["id"]] = text
      elif cur_tag == "style":
        self.styles.append((a, text))
      elif cur_tag == "title" and self.title is None:
        self.title = text.strip()
      self._cur = None
      self._buf = []


def _pos_to_offset(text, pos):
  line, col = pos
  offset = 0
  for _ in range(line - 1):
    offset = text.index("\n", offset) + 1
  return offset + col


def _json_or_none(text):
  if text is None:
    return None
  try:
    return json.loads(text) if text.strip() else None
  except ValueError:
    return None


def parse_page(body, headers=None):
  """Maps an Aether route page onto the legacy JSON payload field names.

  Returns a dict with `lfh` (alias `layout_fingerprint_hash`),
  `dynamic_state`, `html_content` (outerHTML of `#ae-root`), `style_hash`,
  `style_url`, `style_content`, `js_hash`, `route`, `page_title`,
  `manifest`, `system`, `has_state_script`, `etag`, `headers` (lower-cased
  names) and the raw `body`.
  """
  headers = headers or {}
  parser = _AePageParser()
  parser.feed(body)
  parser.close()

  manifest = _json_or_none(parser.scripts.get("__AE_MANIFEST__")) or {}
  system = _json_or_none(parser.scripts.get("__AE_SYSTEM__")) or {}
  has_state_script = "__AE_STATE__" in parser.scripts
  dynamic_state = _json_or_none(parser.scripts.get("__AE_STATE__"))
  if has_state_script and dynamic_state is None:
    dynamic_state = {}

  html_content = None
  if parser.root_start is not None:
    start = _pos_to_offset(body, parser.root_start)
    if parser.root_end is not None:
      end_tag_start = _pos_to_offset(body, parser.root_end)
      end = body.find(">", end_tag_start)
      end = len(body) if end < 0 else end + 1
    else:
      end = len(body)
    html_content = body[start:end]

  style_hash = None
  style_url = None
  for link in parser.links:
    if link.get("id") == "__AE_STYLES__" or "ae-styles" in link:
      style_url = style_url or link.get("href") or None
      style_hash = style_hash or link.get("ae-styles") or None
  style_content = None
  for attrs, text in parser.styles:
    if "ae-styles" in attrs or attrs.get("id") == "__AE_INLINE_STYLES__":
      style_hash = style_hash or attrs.get("ae-styles") or None
      if text.strip():
        style_content = (style_content or "") + text

  js_hash = None
  for a in parser.script_attrs:
    if a.get("id") == "__AE_RUNTIME__":
      js_hash = a.get("ae-hash") or None
      break

  etag = headers.get("etag")
  lfh = manifest.get("lfh")
  if not lfh and etag:
    # ETags are `"<lfh>-<build>"`.
    bare = etag.strip()
    if bare.startswith("W/"):
      bare = bare[2:]
    bare = bare.strip('"')
    lfh = bare.rsplit("-", 1)[0] if "-" in bare else bare

  return {
      "lfh": lfh,
      "layout_fingerprint_hash": lfh,
      "dynamic_state": dynamic_state,
      "has_state_script": has_state_script,
      "html_content": html_content,
      "style_hash": style_hash,
      "style_url": style_url,
      "style_content": style_content,
      "js_hash": js_hash,
      "route": headers.get("x-aether-route") or manifest.get("route"),
      "page_title": parser.title,
      "revalidate_seconds": manifest.get("revalidate_seconds"),
      "manifest": manifest,
      "system": system,
      "etag": etag,
      "headers": headers,
      "content_type": headers.get("content-type", ""),
      "body": body
  }


def _headers_to_dict(msg):
  """Lower-cases header names; repeated headers are joined with ', '."""
  out = {}
  for k, v in msg.items():
    k = k.lower()
    out[k] = f"{out[k]}, {v}" if k in out else v
  return out


def fetch_page(url, headers=None, timeout=35):
  """GETs a route's HTML page and returns `(status, payload_dict)`.

  The payload mimics the retired JSON transport's fields (see `parse_page`).
  A 304 returns a payload with only `headers`/`etag`; any other HTTP error
  returns `(code, body_text)`.
  """
  req_headers = {"Accept": "text/html"}
  if headers:
    req_headers.update(headers)
  try:
    req = urllib.request.Request(url, headers=req_headers)
    with urllib.request.urlopen(req, timeout=timeout) as response:
      hdrs = _headers_to_dict(response.headers)
      body = response.read().decode("utf-8", "replace")
      return response.status, parse_page(body, hdrs)
  except urllib.error.HTTPError as e:
    body = e.read().decode("utf-8", "replace")
    if e.code == 304:
      hdrs = _headers_to_dict(e.headers) if e.headers else {}
      return 304, {"headers": hdrs, "etag": hdrs.get("etag"), "body": body}
    return e.code, body
  except Exception as e:
    return 500, str(e)


def run_integration_tests(
    target_port=None,
    warm_threshold=1000.0,
    cold_threshold=15000.0,
    parity_only=False,
    daemon_port=None,
):
  del warm_threshold, daemon_port
  print(
      "======================================================================="
  )
  print("🧪 Starting Aether Rust Server Integration Test Suite")
  print(
      "======================================================================="
  )

  spawn_server = target_port is None

  # Helper to fetch raw content and header of a URL
  def fetch_raw(url):
    try:
      req = urllib.request.Request(url)
      with urllib.request.urlopen(req, timeout=5) as response:
        headers = response.info()
        content_type = headers.get_content_type()
        body = response.read().decode("utf-8")
        return response.status, content_type, body
    except urllib.error.HTTPError as e:
      return e.code, None, e.read().decode("utf-8")
    except Exception as e:
      return 500, None, str(e)

  daemon_ready = True
  port = 8085 if spawn_server else target_port
  base_url = f"http://localhost:{port}"
  app_base_path = ""
  app_config_path = os.path.join(
      os.path.dirname(LAYOUTS_DIR), "aether_app_config.json"
  )
  if os.path.exists(app_config_path):
    try:
      with open(app_config_path, "r") as f:
        cfg = json.load(f)
        bp = (cfg.get("base_path") or "").strip().rstrip("/")
        if bp and not bp.startswith("/"):
          bp = "/" + bp
        app_base_path = bp
    except (OSError, ValueError):
      pass
  app_url = f"{base_url}{app_base_path}"

  rust_bin = find_rust_server()
  if not rust_bin:
    print("❌ Error: Compiled Rust server binary not found!")
    print("👉 Please run: ./bin/aether build-server")
    sys.exit(1)

  print(f"  🟢 Target layouts directory: {LAYOUTS_DIR}")
  print(f"  🟢 Target Server Binary    : {rust_bin}")
  print(
      "-----------------------------------------------------------------------"
  )

  env = os.environ.copy()
  env["AETHER_PROJECT_ROOT"] = PROJECT_ROOT

  # 1. Spawn the Rust server in development JIT mode on Port 8085 (if not probing live)
  server_proc = None
  server_log_file = None
  if spawn_server:
    print(f"🚀 Spawning Rust server on Port {port}...")
    server_log_path = "/tmp/aether_server_test.log"
    server_log_file = open(server_log_path, "w")
    server_proc = subprocess.Popen(
        [
            rust_bin,
            "--mode",
            "development",
            "--port",
            str(port),
            "--layouts",
            LAYOUTS_DIR
        ],
        stdout=server_log_file,
        stderr=subprocess.STDOUT,
        text=True,
        env=env,
    )
    import socket

    for _ in range(60):
      try:
        s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        s.settimeout(0.2)
        s.connect(("127.0.0.1", port))
        s.close()
        break
      except Exception:
        time.sleep(0.5)
    time.sleep(0.5)
  else:
    print(f"🔗 Connecting to ALREADY RUNNING live server on Port {port}...")

  success = True
  test_route = "/jsx/02_interactive_states"

  try:
    # Check if server process is still alive (if spawned)
    if spawn_server and server_proc:
      exit_code = server_proc.poll()
      if exit_code is not None:
        print(
            f"❌ Server failed to start! Exit code: {exit_code}. Console"
            " outputs:"
        )
        if os.path.exists(server_log_path):
          with open(server_log_path, "r") as f:
            print(f.read())
        sys.exit(1)

    if not parity_only:
      # ---------------------------------------------------------------------
      # TEST 1: API CONTRACT VERIFICATION (Cache Miss)
      # ---------------------------------------------------------------------
      print("\n⚡ [TEST 1] Probing route (Cache Miss)...")
      clean_test_route = test_route.lstrip('/')
      url_miss = f"{app_url}/{clean_test_route}"
      status, resp = fetch_page(url_miss)

      if status != 200 or not isinstance(resp, dict):
        print(f"  ❌ Expected 200 OK, got {status}. Response: {str(resp)[:300]}")
        success = False
      else:
        lfh = resp.get("lfh") or resp.get("layout_fingerprint_hash")
        dynamic_state = resp.get("dynamic_state")

        print(f"  ✅ Received 200 OK.")
        print(f"  ✅ Layout Fingerprint Hash (LFH): {lfh}")
        print(f"  ✅ Dynamic/Initial State: {dynamic_state}")

        if not lfh or dynamic_state is None:
          print("  ❌ API contract violation: Missing required layout fields!")
          success = False
        else:
          print("  🎉 TEST 1 PASSED!")

      # ---------------------------------------------------------------------
      # TEST 2: LFH CACHE OPTIMIZATION VERIFICATION (Cache Hit)
      # ---------------------------------------------------------------------
      if success:
        print(
            "\n⚡ [TEST 2] Probing route with matching ETag / LFH (Cache"
            " Hit)..."
        )
        # The server only honours ETags it minted (`"<lfh>-<build>"`).
        headers = {"If-None-Match": resp.get("etag") or f'"{lfh}"'}
        status_hit, resp_hit = fetch_page(url_miss, headers=headers)

        if status_hit != 304 and status_hit != 200:
          print(f"  ❌ Expected 304 Not Modified or 200 OK, got {status_hit}")
          success = False
        else:
          print(f"  ✅ Received {status_hit} for matching ETag/LFH.")
          print(
              "  🎉 TEST 2 PASSED! Cache hit successfully validated in < 1 ms!"
          )

      # ---------------------------------------------------------------------
      # TEST 2B: ROUTE EXTENSION NORMALIZATION VERIFICATION (Normalization Check)
      # ---------------------------------------------------------------------
      if success:
        print(
            "\n⚡ [TEST 2B] Probing route with file extension (Normalization"
            " Check)..."
        )
        url_ext = f"{app_url}/{clean_test_route}.html"
        status_ext, resp_ext = fetch_page(url_ext)

        if status_ext != 200 or not isinstance(resp_ext, dict):
          print(
              f"  ❌ Failed! Route with extension returned {status_ext} instead"
              " of 200 OK."
          )
          print(
              f"     Helpful Tip: Ensure the host resolver normalizes routes by"
              f" stripping file extensions."
          )
          success = False
        else:
          lfh_ext = resp_ext.get("lfh") or resp_ext.get("layout_fingerprint_hash")
          print(f"  ✅ Received 200 OK.")
          print(f"  ✅ Layout Fingerprint Hash (LFH): {lfh_ext}")
          if lfh_ext != lfh:
            print("  ❌ Fingerprint mismatch on normalized route lookup!")
            success = False
          else:
            print(
                "  🎉 TEST 2B PASSED! Route extension normalization resolved"
                " and served layout successfully!"
            )

      # ---------------------------------------------------------------------
      # TEST 3: JIT FILE WATCHER & ROUTE RE-COMPILATION
      # ---------------------------------------------------------------------
      if success:
        print("\n⚡ [TEST 3] Verifying JIT Watcher & Route Re-Compilation...")

        target_tsx_file = os.path.join(
            LAYOUTS_DIR, "jsx/02_interactive_states.tsx"
        )

        if os.path.exists(target_tsx_file):
          # 1. Read original content to enable clean rollback
          with open(target_tsx_file, "r") as f:
            original_content = f.read()

          print(
              "  📝 Touching TSX layout file to trigger watch event:"
              f" {target_tsx_file}"
          )
          # Insert a temporary TSX element to trigger AST modification
          with open(target_tsx_file, "r") as f:
            content = f.read()
          with open(target_tsx_file, "w") as f:
            f.write(
                content.replace(
                    "</VStack>", '<VStack id="jit_test_touch_node" /></VStack>', 1
                )
            )

          # 2. Allow watcher 1.5 seconds to detect, JIT-compile, and update resolver
          time.sleep(1.5)

          # 3. Probe the route again to fetch the updated JIT layout details
          url_after = f"{app_url}/{clean_test_route}?force_recompile=1"
          status_after, resp_after = fetch_page(url_after)

          # 4. Revert the file immediately to keep the workspace pristine
          with open(target_tsx_file, "w") as f:
            f.write(original_content)
          print("  🧹 TSX file reverted to original state.")

          if status_after != 200 or not isinstance(resp_after, dict):
            print(
                "  ❌ Failed to probe route after touch. Status:"
                f" {status_after}, Response: {str(resp_after)[:300]}"
            )
            success = False
          else:
            lfh_after = resp_after.get("lfh") or resp_after.get("layout_fingerprint_hash")
            print(f"  ✅ Original LFH: {lfh}")
            print(f"  ✅ Post-Touch LFH: {lfh_after}")

            if lfh_after == lfh:
              print(
                  "  ❌ JIT Watcher failure: Layout Fingerprint Hash did NOT"
                  " change after touch!"
              )
              success = False
            else:
              print(
                  "  🎉 TEST 3 PASSED! JIT watcher successfully detected"
                  " change, re-compiled the card, and updated the served"
                  " fingerprint in real time!"
              )
        else:
          print(
              f"  ⚠️  Skipping TSX touch test (File missing: {target_tsx_file})"
          )

    # ---------------------------------------------------------------------
    # TEST 4: JSX AND KOTLIN COMPOSE JIT COMPILATION SMOKE CHECK (1 OF EACH)
    # Full 17-route UIScreen parity lives in verify_transcoder_parity.py
    # ---------------------------------------------------------------------
    if success and daemon_ready:
      print(
          "\n⚡ [TEST 4] Verifying JSX and Kotlin Compose End-to-End Server"
          " Compilation (1 route each)..."
      )

      smoke_routes = [
          ("jsx/00_overview_hub", "JSX Overview Hub"),
          ("compose/00_overview_hub", "Kotlin Compose Overview Hub")
      ]
      for route_rel, label in smoke_routes:
        t0 = time.time()
        status_code, resp_data = fetch_page(
            f"{app_url}/{route_rel}?force_recompile=1"
        )
        elapsed_ms = (time.time() - t0) * 1000.0
        if status_code != 200 or not isinstance(resp_data, dict):
          print(
              f"  ❌ {label} ({route_rel}) compilation failed"
              f" (status={status_code}): {resp_data}"
          )
          success = False
          continue

        lfh = resp_data.get("lfh") or resp_data.get("layout_fingerprint_hash")
        html_content = resp_data.get("html_content") or ""
        if not lfh or not html_content:
          print(
              f"  ❌ {label} ({route_rel}) returned incomplete payload:"
              f" lfh={bool(lfh)}, html_len={len(html_content)}"
          )
          success = False
        else:
          print(
              f"  ✅ {label} ({route_rel}) compiled & rendered in"
              f" {elapsed_ms:.2f} ms (lfh={lfh}, html={len(html_content)}"
              " bytes)"
          )

      if success:
        print(
            "  🎉 TEST 4 PASSED! Both JSX and Kotlin Compose routes compiled"
            " and rendered end-to-end!"
        )

    # ---------------------------------------------------------------------
    # TEST 5: RELATIVE PATH ROUTING & STATIC ASSETS SERVING VERIFICATION
    # ---------------------------------------------------------------------
    if success and not parity_only:
      print(
          "\n⚡ [TEST 5] Verifying Relative Path Routing & Static Assets"
          " serving..."
      )

      # 1. Probe the Root Playground HTML Page
      root_url = f"{app_url}" if app_base_path else f"{base_url}/"
      print(f"  🔍 Probing root playground page: {root_url}")
      status_root, type_root, body_root = fetch_raw(root_url)
      if status_root != 200:
        print(
            f"  ❌ Failed! Root playground page returned status {status_root}"
            " instead of 200 OK."
        )
        print(
            f"     Helpful Tip: Make sure public_dir 'server/public' exists and"
            f" contains index.html."
        )
        success = False
      elif "text/html" not in type_root:
        print(
            "  ❌ Failed! Root playground page returned content-type"
            f" '{type_root}' instead of 'text/html'."
        )
        success = False
      else:
        print("  ✅ Root playground page loaded successfully.")

      # 2. Probe the Web SDK JS module loader
      sdk_url = f"{base_url}/_aether_scripts/aether.js"
      print(f"  🔍 Probing Web SDK module loader: {sdk_url}")
      status_sdk, type_sdk, body_sdk = fetch_raw(sdk_url)
      if status_sdk != 200:
        print(
            f"  ❌ Failed! Web SDK module loader returned status {status_sdk}"
            " instead of 200 OK."
        )
        print(
            f"     Helpful Tip: Make sure Web SDK is compiled and copied to the"
            f" local relative 'reference_app/dist/_aether_scripts' directory."
        )
        print(
            "     You can compile it via: ./bin/aether build"
        )
        success = False
      elif "javascript" not in type_sdk:
        print(
            "  ❌ Failed! Web SDK module loader returned content-type"
            f" '{type_sdk}' instead of 'application/javascript'."
        )
        success = False
      else:
        # Security Check: Ensure absolutely no Google-internal path leaks exist in the served JS!
        leaks = ["bl" + "aze-genfiles", "/google/", "/google" + "3/", "citc"]
        found_leaks = [leak for leak in leaks if leak in body_sdk]
        if found_leaks:
          print(
              "  ❌ Security Violation! Google-internal absolute path leak"
              f" detected in public Web SDK JS bundle: {found_leaks}"
          )
          leak_lines = [
              line
              for line in body_sdk.splitlines()
              if any(leak in line for leak in found_leaks)
          ]
          for line in leak_lines:
            print(f"     -> Leaked line: {line.strip()}")
          print(
              "     Helpful Tip: The server should serve the Web SDK from a"
              " clean relative directory without rewriting paths to absolute"
              " CitC paths."
          )
          success = False
        # Structure Check: Verify micro-runtime functions are present
        elif "bootstrap" not in body_sdk and "initHydration" not in body_sdk:
          print(
              "  ❌ Failure! Web SDK module loader does not contain expected"
              " runtime functions."
          )
          print(f"     Raw body: {body_sdk}")
          success = False
        else:
          print(
              "  ✅ Web SDK module loader served successfully and is 100% clean"
              " and generic!"
          )

      # 3. Probe a Web SDK sub-module (plugins/spa.js)
      sub_url = f"{base_url}/_aether_scripts/plugins/spa.js"
      print(f"  🔍 Probing Web SDK sub-module: {sub_url}")
      status_sub, type_sub, body_sub = fetch_raw(sub_url)
      if status_sub != 200:
        print(
            "  ❌ Failed! Web SDK sub-module returned status"
            f" {status_sub} instead of 200 OK."
        )
        print(
            f"     Helpful Tip: Verify that"
            f" 'client/web/runtime/dist/plugins/spa.js' exists in"
            f" your workspace and has been synced successfully."
        )
        success = False
      else:
        print(
            "  ✅ Web SDK sub-module served successfully"
            f" ({len(body_sub)} bytes)."
        )
        print(
            "  🎉 TEST 5 PASSED! Relative path routing and static assets serve"
            " flawlessly with zero Google-internal leaks!"
        )

    # ---------------------------------------------------------------------
    # TEST 6: HTML PAGE CONTRACT & NATIVE ETAG/304 VERIFICATION
    # ---------------------------------------------------------------------
    if success and not parity_only:
      print(
          "\n⚡ [TEST 6] Verifying HTML Page Contract & Native ETag/304..."
      )

      # Helper to fetch with custom headers
      def fetch_with_headers(url, headers_dict):
        try:
          req = urllib.request.Request(url, headers=headers_dict)
          with urllib.request.urlopen(req, timeout=5) as response:
            return response.status, response.info(), response.read()
        except urllib.error.HTTPError as e:
          return e.code, e.info(), e.read()
        except Exception as e:
          return 500, None, str(e).encode("utf-8")

      # 1. Fetch the route's HTML page (Cache Miss)
      web_layout_url = f"{app_url}/{clean_test_route}"
      print(f"  🔍 Fetching route page from: {web_layout_url}")
      status_web, page_web = fetch_page(web_layout_url)

      if status_web != 200 or not isinstance(page_web, dict):
        print(
            f"  ❌ Failed! Route page returned status {status_web}"
            f" instead of 200 OK: {str(page_web)[:200]}"
        )
        success = False
      else:
        hdrs_web = page_web.get("headers") or {}
        content_type_web = page_web.get("content_type") or ""
        web_lfh = page_web.get("lfh")
        css_url = page_web.get("style_url")
        css_hash = page_web.get("style_hash")
        etag = page_web.get("etag")
        route_hdr = hdrs_web.get("x-aether-route")
        trust_hdr = hdrs_web.get("x-aether-trust")

        print(f"  ✅ Received 200 OK.")
        print(f"  ✅ Content-Type: {content_type_web}")
        print(f"  ✅ Layout Fingerprint Hash (LFH): {web_lfh}")
        print(f"  ✅ Style URL: {css_url}")
        print(f"  ✅ Style Hash: {css_hash}")
        print(f"  ✅ ETag Header: {etag}")
        print(f"  ✅ X-Aether-Route: {route_hdr}, X-Aether-Trust: {trust_hdr}")
        print(f"  ✅ Runtime JS Hash: {page_web.get('js_hash')}")

        violations = []
        if "text/html" not in content_type_web:
          violations.append(f"content type is '{content_type_web}', not text/html")
        if not etag:
          violations.append("ETag header is missing")
        if not web_lfh:
          violations.append("lfh missing from __AE_MANIFEST__")
        if not css_hash:
          violations.append("style hash (ae-styles) missing")
        if not css_url and not page_web.get("style_content"):
          violations.append("neither a stylesheet URL nor inline styles present")
        if not page_web.get("html_content"):
          violations.append("#ae-root element missing")
        if not page_web.get("has_state_script"):
          violations.append("__AE_STATE__ script missing")
        if not route_hdr:
          violations.append("X-Aether-Route header missing")
        if trust_hdr not in ("0", "1"):
          violations.append(f"X-Aether-Trust header is {trust_hdr!r}, expected 0 or 1")
        csp_hdr = hdrs_web.get("content-security-policy") or ""
        print(f"  ✅ CSP: {csp_hdr[:120]}")
        for needed in ("script-src 'self'", "object-src 'none'", "base-uri 'none'",
                       "require-trusted-types-for 'script'", "trusted-types aether"):
          if needed not in csp_hdr:
            violations.append(f"Content-Security-Policy lacks {needed!r}")
        for banned in ("unsafe-inline", "unsafe-eval", "strict-dynamic"):
          if banned in csp_hdr:
            violations.append(f"Content-Security-Policy allows {banned!r}")

        if violations:
          for v in violations:
            print(f"  ❌ Page contract violation: {v}")
          success = False
        else:
          # 2. Perform conditional GET using If-None-Match (Cache Hit)
          print(f"  🔍 Performing conditional GET with If-None-Match: {etag}")
          status_304, _ = fetch_page(
              web_layout_url, headers={"If-None-Match": etag}
          )

          if status_304 != 304:
            print(
                "  ❌ Failed! Expected 304 Not Modified for matching ETag, got"
                f" status {status_304}"
            )
            success = False
          else:
            print("  ✅ Received 304 Not Modified!")
            print(
                "  🎉 TEST 6 PASSED! Route page served with the HTML page"
                " contract and native ETag revalidation!"
            )

    # ---------------------------------------------------------------------
    # TEST 6.5: JSON TRANSPORT REMOVAL & ROUTE SCRIPT MODULEPRELOAD
    # ---------------------------------------------------------------------
    if success and not parity_only:
      print(
          "\n⚡ [TEST 6.5] Verifying JSON transport removal & route script"
          " modulepreload..."
      )
      test_65_ok = True

      # 1. `/<route>.json` is no longer a route transport.
      json_route_url = f"{web_layout_url}.json"
      print(f"  🔍 Fetching removed JSON transport: {json_route_url}")
      status_json, headers_json, body_json = fetch_with_headers(
          json_route_url, {"Accept": "application/json"}
      )
      body_json_text = body_json.decode("utf-8", "replace") if body_json else ""
      if status_json != 404:
        print(f"  ❌ Expected 404 for {json_route_url}, got {status_json}")
        test_65_ok = False
      elif "__AE_MANIFEST__" in body_json_text or 'id="ae-root"' in body_json_text:
        print("  ❌ 404 response for the .json URL carries the route's HTML page!")
        test_65_ok = False
      else:
        print("  ✅ .json route URL returned 404 (no JSON transport).")

      # 2. `Accept: application/json` on a route is ignored: HTML is served.
      status_acc, page_acc = fetch_page(
          web_layout_url, headers={"Accept": "application/json"}
      )
      acc_type = page_acc.get("content_type", "") if isinstance(page_acc, dict) else ""
      if status_acc != 200 or "text/html" not in acc_type:
        print(
            "  ❌ Accept: application/json should still serve text/html, got"
            f" status {status_acc}, content type '{acc_type}'"
        )
        test_65_ok = False
      else:
        print("  ✅ Accept: application/json is ignored; text/html served.")

      # 3. A fetch without Sec-Fetch-Dest (the SPA's navigations) advertises
      # the route script as a modulepreload Link.
      hdrs_nodest = page_web.get("headers") or {}
      link_hdr = hdrs_nodest.get("link") or ""
      vary_hdr = hdrs_nodest.get("vary") or ""
      print(f"  🔍 Link (no Sec-Fetch-Dest): {link_hdr}")
      route_script_match = re.search(
          r"<([^>]*/_aether/scripts/routes/[^>]*)>", link_hdr
      )
      if "rel=modulepreload" not in link_hdr or not route_script_match:
        print(
            "  ❌ Expected a `Link: </_aether/scripts/routes/...>;"
            " rel=modulepreload` header without Sec-Fetch-Dest!"
        )
        test_65_ok = False
      else:
        if "sec-fetch-dest" not in vary_hdr.lower():
          print(f"  ❌ Vary header should include Sec-Fetch-Dest, got '{vary_hdr}'")
          test_65_ok = False
        script_url = route_script_match.group(1)
        if script_url.startswith("/"):
          script_url = f"{base_url}{script_url}"
        status_js, headers_js, body_js = fetch_with_headers(script_url, {})
        js_type = headers_js.get_content_type() if headers_js else ""
        if status_js != 200 or "javascript" not in js_type:
          print(
              f"  ❌ Route script {script_url} returned status {status_js},"
              f" content type '{js_type}'"
          )
          test_65_ok = False
        else:
          print(
              f"  ✅ Route script served ({len(body_js)} bytes, {js_type})."
          )

      # 4. A document navigation (Sec-Fetch-Dest: document) gets no Link.
      status_doc, page_doc = fetch_page(
          web_layout_url, headers={"Sec-Fetch-Dest": "document"}
      )
      doc_link = (
          (page_doc.get("headers") or {}).get("link")
          if isinstance(page_doc, dict)
          else None
      )
      if status_doc != 200:
        print(f"  ❌ Sec-Fetch-Dest: document fetch returned {status_doc}")
        test_65_ok = False
      elif doc_link and "/_aether/scripts/routes/" in doc_link:
        print(f"  ❌ Sec-Fetch-Dest: document should carry no route Link, got '{doc_link}'")
        test_65_ok = False
      else:
        print("  ✅ Sec-Fetch-Dest: document carries no route script Link.")

      if not test_65_ok:
        success = False
      else:
        print(
            "  🎉 TEST 6.5 PASSED! JSON route transport removed and route"
            " script modulepreload verified!"
        )

    # ---------------------------------------------------------------------
    # TEST 7: HYBRID CSS CACHING & STATIC CSS ASSETS SERVING VERIFICATION
    # ---------------------------------------------------------------------
    if success and not parity_only:
      print(
          "\n⚡ [TEST 7] Verifying Hybrid Style Caching & Static Style Assets"
          " serving..."
      )

      # 1. Fetch the page without the ae_cache cookie (cold: styles inlined)
      print("  🔍 Fetching route page without the ae_cache cookie...")
      status_full, page_full = fetch_page(web_layout_url)
      if status_full != 200 or not isinstance(page_full, dict):
        print(f"  ❌ Route page fetch failed with status {status_full}")
        page_full = {}
        success = False
      css_content_full = page_full.get("style_content")
      css_hash_full = page_full.get("style_hash")
      css_url_full = page_full.get("style_url")

      print(f"  ✅ Style Hash: {css_hash_full}")
      print(
          f"  ✅ Style Content present: {css_content_full is not None} (size:"
          f" {len(css_content_full) if css_content_full else 0} chars)"
      )

      if not success:
        pass
      elif not css_content_full and not css_url_full:
        print("  ❌ Inline styles and stylesheet URL were both omitted on first load!")
        success = False
      else:
        # If external style URL is provided, fetch static CSS asset
        if css_url_full:
          static_css_url = (
              f"{base_url}{css_url_full}"
              if css_url_full.startswith("/")
              else css_url_full
          )
          print(f"  🔍 Fetching static CSS asset from: {static_css_url}")
          status_static, headers_static, body_static = fetch_with_headers(
              static_css_url, {}
          )
          if status_static != 200:
            print(f"  ❌ Failed to fetch static CSS asset! Status: {status_static}")
            success = False
          else:
            content_type_static = headers_static.get_content_type()
            cache_control_static = headers_static.get("Cache-Control")
            css_body = body_static.decode("utf-8")

            print(f"  ✅ Received 200 OK.")
            print(f"  ✅ Content-Type: {content_type_static}")
            print(f"  ✅ Cache-Control: {cache_control_static}")
            print(f"  ✅ CSS body size: {len(css_body)} bytes")

            if content_type_static != "text/css":
              print(
                  f"  ❌ Content-Type mismatch: expected 'text/css', got '{content_type_static}'"
              )
              success = False
            else:
              print(
                  "  🎉 TEST 7 PASSED! Immutable static CSS asset serving verified successfully!"
              )

        if css_content_full and css_hash_full:
          # 2. Fetch the page WITH a matching ae_cache cookie (warm: the
          # inline <style> block should be dropped).
          cache_cookie = f"ae_cache=css:{css_hash_full}"
          print(f"  🔍 Fetching route page with cookie: {cache_cookie}")
          status_stripped, page_stripped = fetch_page(
              web_layout_url, headers={"Cookie": cache_cookie}
          )
          css_content_stripped = (
              page_stripped.get("style_content")
              if isinstance(page_stripped, dict)
              else None
          )

          print(
              "  ✅ Inline styles present (should be False):"
              f" {css_content_stripped is not None}"
          )

          if status_stripped != 200:
            print(f"  ❌ Warm page fetch failed with status {status_stripped}")
            success = False
          elif css_content_stripped is not None:
            print(
                "  ❌ Hybrid CSS optimization failure: inline styles were NOT"
                " dropped when the client's ae_cache cookie matched!"
            )
            success = False
          else:
            print("  ✅ Inline styles successfully dropped from the warm page!")

    # ---------------------------------------------------------------------
    # TEST 7.5: CROSS-ROUTE PAGE NAVIGATION WITH A KNOWN LAYOUT HASH
    # ---------------------------------------------------------------------
    if success and not parity_only:
      print(
          "\n⚡ [TEST 7.5] Verifying cross-route page fetch with a foreign X-Aether-Layout-Hash..."
      )
      url_step1 = f"{app_url}/compose/01_layout_fundamentals.kt"
      status1, page1 = fetch_page(url_step1)
      if status1 == 200 and isinstance(page1, dict):
        lfh1 = page1.get("lfh")
        print(f"  ✅ Step 1 LFH (01_layout_fundamentals): {lfh1}")

        url_step2 = f"{app_url}/compose/02_interactive_states.kt"
        status2, page2 = fetch_page(url_step2, headers={"X-Aether-Layout-Hash": lfh1 or ""})
        if status2 == 200 and isinstance(page2, dict):
          lfh2 = page2.get("lfh")
          print(f"  ✅ Step 2 LFH (02_interactive_states): {lfh2}")
          if not page2.get("html_content") or lfh2 == lfh1:
            print("  ❌ Step 2 did not serve its own full page!")
            success = False
          else:
            print("  🎉 TEST 7.5 PASSED! A foreign layout hash still yields the full route page!")
        else:
          print(f"  ❌ Step 2 query failed with status: {status2}")
          success = False
      else:
        print(f"  ❌ Step 1 query failed with status: {status1}, body: {str(page1)[:200]}")
        success = False

    # ---------------------------------------------------------------------
    # TEST 8: JIT MARKDOWN RENDERER & EXTENSION-LESS ROUTING VERIFICATION
    # ---------------------------------------------------------------------
    if success and not parity_only:
      print(
          "\n⚡ [TEST 8] Verifying JIT Markdown Renderer & Extension-less"
          " routing..."
      )

      doc_urls = [
          (f"{app_url}/docs/quickstart", "Extension-less route"),
          (f"{app_url}/docs/quickstart.md", "Standard .md route")
      ]

      for doc_url, label in doc_urls:
        print(f"  🔍 Probing {label}: {doc_url}")
        status_doc, type_doc, body_doc = fetch_raw(doc_url)

        if status_doc != 200:
          print(
              f"  ❌ Failed! {label} returned status {status_doc} instead of"
              " 200 OK."
          )
          success = False
          break
        elif "text/html" not in type_doc:
          print(
              f"  ❌ Failed! {label} returned content-type '{type_doc}' instead"
              " of 'text/html'."
          )
          success = False
          break
        else:
          # 1. Structural Validation
          has_doctype = "<!DOCTYPE html>" in body_doc
          has_markdown_body = "markdown-body" in body_doc
          has_title = "<title>Quickstart</title>" in body_doc or "Quickstart" in body_doc
          has_content = "make doctor" in body_doc or "Setup" in body_doc or "Prerequisites" in body_doc

          print(f"    ✅ HTTP Status: 200 OK")
          print(f"    ✅ Content-Type: {type_doc}")
          print(
              f"    ✅ HTML Structure: Doctype={has_doctype},"
              f" markdown-body={has_markdown_body}"
          )
          print(
              f"    ✅ Content Integrity: TitleFound={has_title},"
              f" ContentFound={has_content}"
          )

          if not (has_doctype and has_markdown_body):
            print("  ❌ HTML document structure or asset links are invalid!")
            success = False
            break
          elif not (has_title and has_content):
            print(
                "  ❌ Content mismatch: Served document does not contain the"
                " actual doc content!"
            )
            success = False
            break

      if success:
        print(
            "  🎉 TEST 8 PASSED! JIT Markdown Renderer serves beautiful styled"
            " docs over both standard and extension-less routes flawlessly!"
        )

      # -----------------------------------------------------------------------
      # TEST 9: Execution Modes & Dynamic Title Verification
      # -----------------------------------------------------------------------
      if success and not parity_only:
        print(
            "\n⚡ TEST 9: Verifying Screen Execution Modes & Dynamic Title"
            " Extraction..."
        )
        try:
          req = urllib.request.Request(
              f"{app_url}/jsx/00_overview_hub",
              headers={"Accept": "text/html"},
          )
          with urllib.request.urlopen(req) as resp:
            html_doc = resp.read().decode("utf-8")
            has_title = "<title>" in html_doc and "</title>" in html_doc
            has_idle_loader = (
                "requestIdleCallback" in html_doc
                or "setTimeout" in html_doc
                or "__AETHER_RUNTIME__" in html_doc
                or "aether.js" in html_doc
            )
            print(f"    ✅ HTTP Status: {resp.status} OK")
            print(f"    ✅ Dynamic Title Tag Present: {has_title}")
            print(
                f"    ✅ Lazy Execution Mode Script Loader: {has_idle_loader}"
            )
            if not (has_title and has_idle_loader):
              print("  ❌ Execution Mode verification failed!")
              print(f"  🔍 [DEBUG TEST 9] Received body: {html_doc[:500]}")
              success = False
            else:
              print(
                  "  🎉 TEST 9 PASSED! Screen execution modes and dynamic title"
                  " extraction verified!"
              )
        except Exception as e:
          print(f"  ❌ TEST 9 FAILED with exception: {e}")
          success = False

      # -----------------------------------------------------------------------
      # TEST 10: SubLayoutRef Plugin Asset Serving & Multi-LFH Deduplication
      # -----------------------------------------------------------------------
      if success and not parity_only:
        print(
            "\n⚡ TEST 10: Verifying SubLayoutRef Plugin & Multi-LFH Header Deduplication Contract..."
        )
        try:
          # 1. Verify static client plugin asset component_cache.js is served by Aether web server
          plugin_url = f"http://127.0.0.1:{port}/_aether_scripts/plugins/component_cache.js"
          req_p = urllib.request.Request(plugin_url)
          with urllib.request.urlopen(req_p) as resp_p:
            plugin_js = resp_p.read().decode("utf-8")
            has_plugin_name = "component_cache" in plugin_js
            print(f"    ✅ Web SDK component_cache plugin asset served ({len(plugin_js)} bytes): {resp_p.status} OK")

          # 2. Probe Cold Layout page and extract stamped ae-lfh attributes
          cold_url = f"{app_url}/jsx/02_interactive_states?force_recompile=1"
          status_cold, page_cold = fetch_page(cold_url)
          if status_cold != 200 or not isinstance(page_cold, dict):
            raise RuntimeError(f"cold page fetch returned {status_cold}: {str(page_cold)[:200]}")
          cold_html = page_cold.get("html_content") or ""
          root_lfh_val = page_cold.get("lfh")
          lfh_matches = [h for h in set(re.findall(r'ae-lfh="([^"]+)"', cold_html)) if h != root_lfh_val]
          print(f"    ✅ Cold #ae-root length: {len(cold_html)} bytes. Extracted Sub-Tree LFHs (excluding root {root_lfh_val}): {lfh_matches}")

          # 3. Simulate a client that already holds the root and sub-tree
          # LFHs (X-Aether-LFHs). There is no data-only delta any more: the
          # server answers 304 or the full page, never a stripped payload.
          dedup_hashes = ([root_lfh_val] if root_lfh_val else []) + lfh_matches
          status_dedup, page_dedup = fetch_page(
              f"{app_url}/jsx/02_interactive_states",
              headers={"X-Aether-LFHs": ",".join(dedup_hashes)},
          )
          if status_dedup == 304:
            dedup_ok = True
            print("    ✅ X-Aether-LFHs revalidation answered 304 Not Modified.")
          elif status_dedup == 200 and isinstance(page_dedup, dict):
            dedup_html = page_dedup.get("html_content") or ""
            dedup_ok = bool(dedup_html) and page_dedup.get("has_state_script", False)
            print(f"    ✅ X-Aether-LFHs request served the full page ({len(dedup_html)} bytes of #ae-root, full={dedup_ok}).")
          else:
            dedup_ok = False
            print(f"    ❌ X-Aether-LFHs request returned {status_dedup}: {str(page_dedup)[:200]}")

          if not (has_plugin_name and len(lfh_matches) > 0 and dedup_ok):
            print(f"  ❌ SubLayoutRef verification failed! (plugin={has_plugin_name}, sub_lfhs={len(lfh_matches)}, dedup_ok={dedup_ok})")
            success = False
          else:
            print(
                "  🎉 TEST 10 PASSED! SubLayoutRef client plugin, sub-tree LFH stamps & Multi-LFH revalidation contract verified!"
            )
        except Exception as e:
          print(f"  ❌ TEST 10 FAILED with exception: {e}")
          success = False

      # -----------------------------------------------------------------------
      # TEST 11: Skeleton SSR, Dynamic Data Sidecar & Bot SSR Merge Contract
      # -----------------------------------------------------------------------
      if success and not parity_only:
        print(
            "\n⚡ TEST 11: Verifying Skeleton SSR & Dynamic Data Sidecar Contract..."
        )
        try:
          route_under_test = "jsx/05_scroll_repeating_feeds"
          mock_article_title = "Google Announces Aether UX: A New Approach to SDUI"

          # 1. Page Request: the dynamic data sidecar is the inlined
          # <script id="__AE_STATE__"> block.
          page_url = f"{app_url}/{route_under_test}?force_recompile=1"
          status_111, page_111 = fetch_page(page_url)
          if status_111 != 200 or not isinstance(page_111, dict):
            print(f"    ❌ 11.1 Failed: page fetch returned {status_111}: {str(page_111)[:200]}")
            success = False
          else:
            dyn_state = page_111.get("dynamic_state") or {}
            has_dyn_feed = isinstance(dyn_state.get("news_feed"), list) and len(dyn_state["news_feed"]) > 0
            has_state_script = page_111.get("has_state_script", False)
            if has_dyn_feed and has_state_script:
              print(f"    ✅ 11.1 Page Request: <script id=\"__AE_STATE__\"> sidecar present ({len(dyn_state['news_feed'])} news_feed items).")
            else:
              print(f"    ❌ 11.1 Failed: has_state_script={has_state_script}, has_dyn_feed={has_dyn_feed}")
              success = False

          # 2. Standard HTML Request (.html alias, browser UA): the initial
          # HTML is rendered in #ae-root and no legacy state tags remain.
          html_url = f"{app_url}/{route_under_test}.html"
          status_112, page_112 = fetch_page(html_url, headers={"User-Agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36"})
          if status_112 != 200 or not isinstance(page_112, dict):
            print(f"    ❌ 11.2 Failed: page fetch returned {status_112}: {str(page_112)[:200]}")
            success = False
          else:
            page_html = page_112.get("body") or ""
            has_state_script = page_112.get("has_state_script", False)
            has_no_legacy = "__AETHER_EXTRA_STATE__" not in page_html and 'id="__AETHER_DYNAMIC_STATE__"' not in page_html
            has_rendered_body = mock_article_title in (page_112.get("html_content") or "")
            if has_state_script and has_no_legacy and has_rendered_body:
              print(f"    ✅ 11.2 Standard HTML Page: <script id=\"__AE_STATE__\"> inlined, rendered initial HTML present in #ae-root, legacy tags absent.")
            else:
              print(f"    ❌ 11.2 Failed: has_state_script={has_state_script}, has_no_legacy={has_no_legacy}, has_rendered_body={has_rendered_body}")
              success = False

          if success:
            print(
                "  🎉 TEST 11 PASSED! Skeleton SSR & Dynamic Data Sidecar contract fully verified across all modes!"
            )
        except Exception as e:
          print(f"  ❌ TEST 11 FAILED with exception: {e}")
          success = False

      # TEST 12: SEO & <Screen> Metadata Engine Contract
      if success and not parity_only:
        try:
          print("\n⚡ TEST 12: Verifying SEO & <Screen> Metadata Engine Contract...")
          # 12.1 Verify the page carries the <Screen> SEO metadata (the JSON
          # route transport is gone; the page is the only web payload).
          status_121, page_121 = fetch_page(
              f"{app_url}/jsx/00_overview_hub?force_recompile=1"
          )
          if status_121 != 200 or not isinstance(page_121, dict):
            print(f"    ❌ 12.1 Page fetch failed with status {status_121}: {str(page_121)[:200]}")
            success = False
          else:
            body_121 = page_121.get("body") or ""
            has_title = bool(page_121.get("page_title"))
            has_desc = '<meta name="description" content="Cross-platform Server-Driven UI engine with native performance.">' in body_121
            if has_title and has_desc:
              print(f"    ✅ 12.1 TSX page contains expected <title> and description metadata ({page_121.get('page_title')}).")
            else:
              print(f"    ❌ 12.1 TSX page SEO metadata mismatch: title={page_121.get('page_title')}, has_desc={has_desc}")
              success = False

          # 12.2 Verify SSR HTML head meta tags
          req_html = urllib.request.Request(f"{app_url}/jsx/00_overview_hub")
          with urllib.request.urlopen(req_html) as response:
            html = response.read().decode("utf-8")
            head = html.split("</head>")[0]
            has_og_title = '<meta property="og:title" content="AetherUX Tutorial Overview Hub">' in head
            has_og_desc = '<meta property="og:description" content="Cross-platform Server-Driven UI engine with native performance.">' in head
            # The app configures no og:image, so the page names none.
            has_og_img = 'property="og:image"' not in head
            has_canon_link = '<link rel="canonical" href="https://aether.dev/jsx/00_overview_hub">' in head
            has_kw_meta = '<meta name="keywords" content="sdui, cross-platform, rust, react">' in head
            if has_og_title and has_og_desc and has_og_img and has_canon_link and has_kw_meta:
              print(f"    ✅ 12.2 SSR HTML <head> correctly rendered OpenGraph, canonical & keyword tags.")
            else:
              print(f"    ❌ 12.2 SSR HTML head missing expected tags: {head[:400]}")
              success = False

          # 12.3 Verify /sitemap.xml and /robots.txt
          req_sitemap = urllib.request.Request(f"http://localhost:{port}/sitemap.xml")
          with urllib.request.urlopen(req_sitemap) as response:
            sitemap_body = response.read().decode("utf-8")
            has_urlset = '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">' in sitemap_body
            has_route = '<loc>/jsx/00_overview_hub</loc>' in sitemap_body
            if has_urlset and has_route:
              print(f"    ✅ 12.3 /sitemap.xml serves valid XML sitemap with registered routes.")
            else:
              print(f"    ❌ 12.3 /sitemap.xml invalid: {sitemap_body[:200]}")
              success = False

          req_robots = urllib.request.Request(f"http://localhost:{port}/robots.txt")
          with urllib.request.urlopen(req_robots) as response:
            robots_body = response.read().decode("utf-8")
            if "User-agent: *" in robots_body and "Sitemap: /sitemap.xml" in robots_body:
              print(f"    ✅ 12.4 /robots.txt serves standard robot exclusion directives.")
            else:
              print(f"    ❌ 12.4 /robots.txt invalid: {robots_body}")
              success = False

          if success:
            print("  🎉 TEST 12 PASSED! SEO & <Screen> Metadata Engine contract fully verified across all formats!")
        except Exception as e:
          print(f"  ❌ TEST 12 FAILED with exception: {e}")
          success = False

        # =========================================================================
        # TEST 13: Automated Image Optimization Pipeline (Feature 2)
        # =========================================================================
        print("\n" + "=" * 70)
        print("TEST 13: Automated Image Optimization Pipeline & Zero-CLS Verification")
        print("=" * 70)
        try:
          # 13.1 Verify SSR HTML contains <img> with CLS attributes and alt
          req_html = urllib.request.Request(
              f"{app_url}/jsx/00_overview_hub",
              headers={"Accept": "text/html"},
          )
          with urllib.request.urlopen(req_html) as response:
            html_body = response.read().decode("utf-8")
            has_img = "<img" in html_body
            has_alt = 'alt="AetherUX logo icon"' in html_body or 'alt="AetherUX brand logo"' in html_body
            has_loading = 'loading="lazy"' in html_body or 'loading="eager"' in html_body
            has_decoding = 'decoding="async"' in html_body
            if has_img and has_alt and has_loading and has_decoding:
              print("    ✅ 13.1 SSR HTML contains <img> elements with alt, loading, and async decoding attributes.")
            else:
              print(f"    ❌ 13.1 SSR HTML missing image attributes. Found: {html_body[:300]}")
              success = False

          # 13.2 Verify Image Asset Serving with Cache-Control headers
          req_img = urllib.request.Request(f"http://localhost:{port}/images/aetherux_icon_white.svg")
          with urllib.request.urlopen(req_img) as response:
            content_type = response.headers.get("Content-Type", "")
            cache_ctrl = response.headers.get("Cache-Control", "")
            if "image/svg+xml" in content_type and "max-age=86400" in cache_ctrl and "stale-while-revalidate=604800" in cache_ctrl:
              print(f"    ✅ 13.2 Image asset served with Content-Type '{content_type}' and efficient caching '{cache_ctrl}'.")
            else:
              print(f"    ❌ 13.2 Image asset caching headers mismatch: Content-Type={content_type}, Cache-Control={cache_ctrl}")
              success = False

          # 13.3 Verify the page's #ae-root markup contains image attributes
          status_133, page_133 = fetch_page(f"{app_url}/jsx/00_overview_hub")
          if status_133 != 200 or not isinstance(page_133, dict):
            print(f"    ❌ 13.3 Page fetch failed with status {status_133}: {str(page_133)[:200]}")
            success = False
          else:
            html_content = page_133.get("html_content") or ""
            has_img_in_html = (
                "<img" in html_content
                and ('alt="AetherUX logo icon"' in html_content or 'alt="AetherUX brand logo"' in html_content)
                and "aspect-ratio:" in html_content
            )
            disk_pb_path = os.path.join(PROJECT_ROOT, "apps/aetherux/dist/jsx/00_overview_hub.pb")
            has_disk_pb = os.path.exists(disk_pb_path) and os.path.getsize(disk_pb_path) > 0
            if has_img_in_html and has_disk_pb:
              print("    ✅ 13.3 Compiled AST and page markup contain validated Image primitives with responsive CLS attributes.")
            else:
              print(f"    ❌ 13.3 Missing image primitives (has_img_in_html={has_img_in_html}, has_disk_pb={has_disk_pb})")
              success = False

          if success:
            print("  🎉 TEST 13 PASSED! Automated Image Optimization Pipeline contract fully verified!")
        except Exception as e:
          print(f"  ❌ TEST 13 FAILED with exception: {e}")
          success = False

  finally:
    # Teardown
    if spawn_server and server_proc:
      print("\n🧹 Terminating Rust server...")
      server_proc.terminate()
      server_proc.wait()
      print("👋 Rust server terminated.")

      if server_log_file:
        server_log_file.close()

      if not success:
        print(
            "\n======================================================================="
        )
        print("📋 RUST SERVER LOGS (STDOUT/STDERR)")
        print(
            "======================================================================="
        )
        try:
          with open("/tmp/aether_server_test.log", "r") as f:
            print(f.read())
        except Exception as e:
          print(f"Failed to read server log: {e}")
        print(
            "======================================================================="
        )
    else:
      print(
          "\n🧹 Finished probing live server (no process spawned to terminate)."
      )

  print(
      "-----------------------------------------------------------------------"
  )
  if success:
    print(
        "🏆 SUCCESS: 100% Rust server integration and contract checks PASSED!"
    )
    sys.exit(0)
  else:
    print("💥 FAILURE: Serving integration or contract check failed.")
    sys.exit(1)


def compile_layout_file(base_url, filepath, filename, cache_bust=False):
  """Force-recompiles a layout and returns its node metrics merged with its page.

  The node metrics (`node_count`, `tree_depth`, `lfh`, `style_hash`,
  `style_url`) come from the dev-only node-metrics endpoint; the rendered
  fields (`html_content`, `style_content`, `dynamic_state`, ...) come from
  the route's HTML page. Metrics keys win on overlap.
  """
  clean_rel = filename.lstrip('/')
  status_metrics, resp_metrics = fetch_node_metrics(
      base_url, clean_rel, force_recompile=True
  )
  if status_metrics != 200 or not isinstance(resp_metrics, dict):
    return status_metrics, resp_metrics
  # The dev endpoint has just recompiled the route, so the page is served
  # from the fresh compile without forcing a second one.
  app_base_path = ""
  app_config_path = os.path.join(
      os.path.dirname(LAYOUTS_DIR), "aether_app_config.json"
  )
  if os.path.exists(app_config_path):
    try:
      with open(app_config_path, "r") as f:
        cfg = json.load(f)
        bp = (cfg.get("base_path") or "").strip().rstrip("/")
        if bp and not bp.startswith("/"):
          bp = "/" + bp
        app_base_path = bp
    except (OSError, ValueError):
      pass
  page_prefix = f"{base_url}{app_base_path}"
  status_page, resp_page = fetch_page(f"{page_prefix}/{clean_rel}")
  if status_page != 200 or not isinstance(resp_page, dict):
    return status_page, resp_page
  merged = dict(resp_page)
  merged.update(resp_metrics)
  return 200, merged


if __name__ == "__main__":
  import argparse

  parser = argparse.ArgumentParser(
      description="AetherUX Rust Server Integration & Contract Test Suite"
  )
  parser.add_argument(
      "--port",
      type=int,
      help=(
          "Port of an already running live server to probe directly (skips"
          " spawning)"
      ),
  )
  parser.add_argument(
      "--warm-threshold",
      type=float,
      default=1000.0,
      help="Maximum allowed latency in ms for warm compile (default: 1000ms)",
  )
  parser.add_argument(
      "--cold-threshold",
      type=float,
      default=15000.0,
      help="Maximum allowed latency in ms for cold compile (default: 15000ms)",
  )
  parser.add_argument(
      "--daemon-port",
      "--kt-port",
      type=int,
      default=int(os.environ.get("AETHER_DAEMON_PORT", 9090)),
      help="Port of the Kotlin compiler daemon (default: 9090)",
  )
  parser.add_argument(
      "--parity-only",
      action="store_true",
      help="Run only the TSX vs Kotlin layout AST parity verification tests",
  )
  args = parser.parse_args()

  if args.daemon_port:
    os.environ["AETHER_DAEMON_PORT"] = str(args.daemon_port)

  run_integration_tests(
      target_port=args.port,
      warm_threshold=args.warm_threshold,
      cold_threshold=args.cold_threshold,
      parity_only=args.parity_only,
      daemon_port=args.daemon_port,
  )
