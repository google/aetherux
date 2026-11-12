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

"""Aether Master Logcat & Telemetry CLI Tool (`bin/aether logs`).

Queries, streams, and formats client and server runtime logs.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

TOOLS_DIR = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.dirname(TOOLS_DIR)


def get_server_endpoint() -> tuple[str, int]:
  host = "127.0.0.1"
  port = 8080
  for cand in [
      os.path.join(PROJECT_ROOT, "apps/aetherux/aether_app_config.json"),
      os.path.join(PROJECT_ROOT, "aether_app_config.json"),
  ]:
    if os.path.isfile(cand):
      try:
        with open(cand, "r", encoding="utf-8") as f:
          data = json.load(f)
          host = data.get("server", {}).get("host", host)
          port = data.get("server", {}).get("port", port)
        break
      except Exception:
        pass
  if host in ("0.0.0.0", "::"):
    host = "127.0.0.1"
  return host, port


def clear_logs(base_url: str) -> None:
  url = f"{base_url}/_aether/api/dev/logs/clear"
  try:
    req = urllib.request.Request(url, data=b"{}", headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=5) as resp:
      if resp.status == 200:
        print("🧹 [Aether Logs] In-memory runtime log buffer cleared.")
      else:
        print(f"⚠️  Server responded with status {resp.status}")
  except urllib.error.URLError as e:
    print(f"❌ Failed to reach Aether server on {base_url}: {e}")
    sys.exit(1)


def query_logs(base_url: str, params: dict[str, str], format_mode: str) -> None:
  query_str = urllib.parse.urlencode({k: v for k, v in params.items() if v is not None})
  url = f"{base_url}/_aether/api/dev/logs"
  if query_str:
    url += f"?{query_str}"

  try:
    with urllib.request.urlopen(url, timeout=10) as resp:
      content_type = resp.headers.get("Content-Type", "")
      raw = resp.read().decode("utf-8")

      if format_mode == "ai" or "markdown" in content_type:
        print(raw.strip())
      elif format_mode == "terminal" or "text/plain" in content_type:
        print(raw, end="")
      elif format_mode == "json":
        try:
          parsed = json.loads(raw)
          print(json.dumps(parsed, indent=2))
        except Exception:
          print(raw)
      else:
        print(raw)
  except urllib.error.URLError as e:
    print(f"❌ Aether development server is offline on {base_url}.")
    print("👉 Start the development server using 'bin/aether dev'.")
    sys.exit(1)


def follow_logs(base_url: str, min_level: str | None, tag_filter: str | None, source_filter: str | None, grep_filter: str | None) -> None:
  url = f"{base_url}/_aether/api/dev/logs/stream"
  print(f"📡 [Aether Logs] Streaming runtime logs from {base_url} (Ctrl+C to stop)...")

  sev_rank = {
      "DEBUG": 0,
      "INFO": 1,
      "WARN": 2,
      "WARNING": 2,
      "ERROR": 3,
      "FATAL": 4,
  }
  target_rank = sev_rank.get(min_level.upper(), 1) if min_level else 1
  grep_re = re.compile(grep_filter, re.IGNORECASE) if grep_filter else None

  try:
    with urllib.request.urlopen(url, timeout=None) as resp:
      for line_bytes in resp:
        line = line_bytes.decode("utf-8", errors="replace").strip()
        if not line.startswith("data:"):
          continue

        data_str = line[len("data:"):].strip()
        if not data_str or data_str == "ping":
          continue

        try:
          entry = json.loads(data_str)
        except Exception:
          continue

        level = entry.get("level", "INFO").upper()
        if sev_rank.get(level, 1) < target_rank:
          continue

        tag = entry.get("tag", "")
        if tag_filter and tag_filter.lower() not in tag.lower():
          continue

        source = entry.get("source", "")
        if source_filter and source_filter.lower() not in source.lower():
          continue

        message = entry.get("message", "")
        stack = entry.get("stack", "")
        if grep_re and not grep_re.search(message) and not grep_re.search(stack):
          continue

        # Format line
        print_log_entry(entry)
        sys.stdout.flush()
  except KeyboardInterrupt:
    print("\n🛑 Stopped log streaming.")
  except urllib.error.URLError as e:
    print(f"\n❌ Disconnected from log stream: {e}")
    sys.exit(1)


def print_log_entry(entry: dict) -> None:
  level = entry.get("level", "INFO").upper()
  badge_map = {
      "FATAL": ("🚨 FATAL", "\033[1;31m"),
      "ERROR": ("❌ ERROR", "\033[31m"),
      "WARN":  ("⚠️  WARN ", "\033[33m"),
      "INFO":  ("ℹ️  INFO ", "\033[36m"),
      "DEBUG": ("🔍 DEBUG", "\033[90m"),
  }
  badge, color = badge_map.get(level, ("ℹ️  INFO ", "\033[36m"))
  reset = "\033[0m"
  dim = "\033[90m"
  bold = "\033[1m"

  ts = entry.get("timestamp", 0)
  secs = ts // 1000
  millis = ts % 1000
  s = secs % 60
  m = (secs // 60) % 60
  h = (secs // 3600) % 24
  dt_str = f"{h:02d}:{m:02d}:{s:02d}.{millis:03d}"

  tag = entry.get("tag", "Runtime")
  msg = entry.get("message", "")
  occ = entry.get("occurrences", 1)
  occ_str = f" {dim}[x{occ}]{reset}" if occ > 1 else ""

  loc = entry.get("location") or {}
  loc_str = ""
  if loc.get("file") or loc.get("line"):
    f = loc.get("file", "unknown")
    l = loc.get("line", 1)
    c = loc.get("column", 1)
    loc_str = f"\n              {dim}--> {f}:{l}:{c}{reset}"

  stack = entry.get("stack")
  stack_str = ""
  if stack:
    lines = [ln.strip() for ln in stack.strip().splitlines()[:4] if ln.strip()]
    if lines:
      stack_str = f"\n              {dim}Stack: " + f"\n                     ".join(lines) + reset

  print(f"{dim}{dt_str}{reset}  {color}{badge}{reset}  [{tag}] {bold}{msg}{reset}{occ_str}{loc_str}{stack_str}")


def main() -> None:
  parser = argparse.ArgumentParser(
      prog="bin/aether logs",
      description="Aether Universal Client & Server Runtime Log Observer.",
  )
  parser.add_argument(
      "--level", "-l",
      choices=["debug", "info", "warn", "error", "fatal", "all"],
      default=None,
      help="Minimum severity level to display (default: info)",
  )
  parser.add_argument(
      "--errors", "-e",
      action="store_true",
      help="Shortcut for --level=error (Fatal and Error only)",
  )
  parser.add_argument(
      "--tag", "-s",
      dest="tag",
      default=None,
      help="Filter by subsystem tag (e.g. -s WebRuntime, -s Network, -s Compose)",
  )
  parser.add_argument(
      "--source",
      default=None,
      help="Filter by client/server source (e.g. web, android, ios, server)",
  )
  parser.add_argument(
      "--grep", "-g",
      default=None,
      help="Regex search pattern on log messages or stack traces",
  )
  parser.add_argument(
      "--epoch",
      type=int,
      default=None,
      help="Filter by specific hot-reload code epoch",
  )
  parser.add_argument(
      "--tail", "-n",
      type=int,
      default=50,
      help="Number of recent log entries to retrieve (default: 50)",
  )
  parser.add_argument(
      "--follow", "-f",
      action="store_true",
      help="Stream incoming logs in real-time",
  )
  parser.add_argument(
      "--clear", "-c",
      action="store_true",
      help="Clear server-side in-memory log buffer and exit",
  )
  parser.add_argument(
      "--format",
      choices=["terminal", "json", "ai"],
      default="terminal",
      help="Output format: terminal (default), json, or ai prompt mode",
  )
  parser.add_argument(
      "--host",
      default=None,
      help="Override Aether server hostname/IP",
  )
  parser.add_argument(
      "--port",
      type=int,
      default=None,
      help="Override Aether server port",
  )

  args = parser.parse_args()

  cfg_host, cfg_port = get_server_endpoint()
  host = args.host or cfg_host
  port = args.port or cfg_port
  base_url = f"http://{host}:{port}"

  if args.clear:
    clear_logs(base_url)
    return

  effective_level = "error" if args.errors else args.level

  if args.follow:
    follow_logs(
        base_url,
        min_level=effective_level,
        tag_filter=args.tag,
        source_filter=args.source,
        grep_filter=args.grep,
    )
    return

  params = {
      "level": effective_level,
      "tag": args.tag,
      "source": args.source,
      "grep": args.grep,
      "epoch": str(args.epoch) if args.epoch is not None else None,
      "limit": str(args.tail),
      "format": args.format,
  }

  query_logs(base_url, params, args.format)


if __name__ == "__main__":
  main()
