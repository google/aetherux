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

"""Publishes a release's npm packages and crates.

  NPM_TOKEN=... python3 tools/publish_packages.py npm --version 0.1.0 --tarballs
  assets
  CARGO_REGISTRY_TOKEN=... python3 tools/publish_packages.py crates

`npm` publishes chart-live's packages (`@aetherux/d3-live`, `mermaid-live`,
`chart-live`) and the `@aetherux/mcp` packages built from the release's MCP
tarballs (tools/package_npm.py). `crates` publishes the chart-live crates.
Both skip what the registry already has at this version, so a failed run can be
repeated, and `--dry-run` builds and packs everything without publishing.

The release workflow (.github/workflows/release.yml) runs this with the
`NPM_TOKEN` and `CRATES_IO_TOKEN` secrets; a maintainer can run it by hand with
their own tokens instead.
"""

import argparse
import email.utils
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CHART_LIVE = os.path.join(ROOT, "chart_live")

# chart-live's npm packages (their directories under chart_live/packages), in
# publishing order.
CHART_LIVE_NPM = ("d3-live", "mermaid-live", "chart-live")

# crates.io's answer when an account publishes new crates faster than it allows
# (a burst of five, then one every ten minutes).
_RATE_LIMITED = re.compile(r"try again after ([^.]+GMT)")

# The chart-live crates, each after the crates it depends on.
CRATES = (
    "chart-live-scene",
    "chart-live-accel",
    "chart-live-ai",
    "chart-live-share",
    "d3-live",
    "d3-live-cli",
    "mermaid-live-compiler",
    "mermaid-live",
    "mermaid-live-cli",
    "chart-live-cli",
    "d3-live-ffi",
    "d3-live-kernels",
    "mermaid-live-ffi",
)


def _run(
    cmd: list[str], cwd: str = ROOT, env: dict[str, str] | None = None
) -> None:
  print("+", " ".join(cmd), flush=True)
  subprocess.run(cmd, cwd=cwd, env=env, check=True)


def _build_d3_live_bundles() -> str:
  """Builds the d3-live JavaScript bundles; returns their directory."""
  package = os.path.join(CHART_LIVE, "packages", "d3-live")
  if not os.path.exists(os.path.join(package, "node_modules")):
    _run(["npm", "install", "--no-audit", "--no-fund"], cwd=package)
  _run(["npm", "run", "build"], cwd=package)
  return os.path.join(package, "dist")


def _npm_published(name: str, version: str) -> bool:
  result = subprocess.run(
      ["npm", "view", f"{name}@{version}", "version"],
      capture_output=True,
      text=True,
  )
  return result.returncode == 0 and result.stdout.strip() == version


def _crate_published(name: str, version: str) -> bool:
  url = f"https://crates.io/api/v1/crates/{name}/{version}"
  request = urllib.request.Request(
      url, headers={"User-Agent": "aetherux-release"}
  )
  try:
    with urllib.request.urlopen(request) as response:
      return response.status == 200
  except urllib.error.HTTPError as e:
    if e.code == 404:
      return False
    raise


def _cargo_publish(name: str) -> None:
  """Publishes crate `name`, waiting out crates.io's new-crate rate limit."""
  cmd = ["cargo", "publish", "-p", name, "--allow-dirty"]
  while True:
    print("+", " ".join(cmd), flush=True)
    result = subprocess.run(cmd, cwd=CHART_LIVE, capture_output=True, text=True)
    sys.stdout.write(result.stdout)
    sys.stderr.write(result.stderr)
    if result.returncode == 0:
      return
    limited = _RATE_LIMITED.search(result.stderr)
    if not limited:
      raise subprocess.CalledProcessError(result.returncode, cmd)
    retry_at = email.utils.parsedate_to_datetime(limited.group(1)).timestamp()
    wait = max(15, int(retry_at - time.time()) + 15)
    print(f"crates.io rate limit; retrying {name} in {wait} s.", flush=True)
    time.sleep(wait)


def _npm_env(work: str) -> dict[str, str]:
  """The environment for `npm publish`: `NPM_TOKEN` in a private npmrc."""
  env = dict(os.environ)
  token = env.get("NPM_TOKEN") or env.get("NODE_AUTH_TOKEN")
  if token:
    npmrc = os.path.join(work, "npmrc")
    with open(npmrc, "w") as f:
      f.write("//registry.npmjs.org/:_authToken=${NPM_PUBLISH_TOKEN}\n")
    env["NPM_PUBLISH_TOKEN"] = token
    env["npm_config_userconfig"] = npmrc
  return env


def publish_npm(version: str, tarballs: str, dry_run: bool) -> None:
  """Publishes the chart-live and @aetherux/mcp npm packages at `version`."""
  for name in CHART_LIVE_NPM:
    with open(os.path.join(CHART_LIVE, "packages", name, "package.json")) as f:
      declared = json.load(f)["version"]
    if declared != version:
      sys.exit(
          f"chart_live/packages/{name}/package.json is at {declared}, not"
          f" {version}"
      )

  _build_d3_live_bundles()
  _run(
      ["sh", os.path.join(CHART_LIVE, "scripts", "build_web.sh")],
      cwd=CHART_LIVE,
  )

  with tempfile.TemporaryDirectory() as work:
    out = os.path.join(work, "npm")
    _run([
        sys.executable,
        os.path.join(ROOT, "tools", "package_npm.py"),
        "--version",
        version,
        "--tarballs",
        tarballs,
        "--out-dir",
        out,
    ])
    # The platform packages before the main package, which lists them as
    # optional dependencies.
    mcp = sorted(glob.glob(os.path.join(out, "aetherux-mcp-*"))) + [
        os.path.join(out, "aetherux-mcp")
    ]
    packages = [
        os.path.join(CHART_LIVE, "packages", n) for n in CHART_LIVE_NPM
    ] + mcp

    env = _npm_env(work)
    publish = ["npm", "publish", "--access", "public"]
    if os.environ.get("GITHUB_ACTIONS") == "true":
      publish.append("--provenance")
    if dry_run:
      publish.append("--dry-run")
    for package in packages:
      with open(os.path.join(package, "package.json")) as f:
        name = json.load(f)["name"]
      if _npm_published(name, version):
        print(f"{name}@{version} is already published; skipping.")
        continue
      _run(publish, cwd=package, env=env)


def publish_crates(dry_run: bool) -> None:
  """Publishes the chart-live crates at their workspace versions."""
  bundles = _build_d3_live_bundles()
  assets = os.path.join(CHART_LIVE, "crates", "d3-live", "assets")
  os.makedirs(assets, exist_ok=True)
  for bundle in glob.glob(os.path.join(bundles, "*.min.js")):
    shutil.copy(bundle, assets)

  metadata = json.loads(
      subprocess.run(
          ["cargo", "metadata", "--no-deps", "--format-version", "1"],
          cwd=CHART_LIVE,
          capture_output=True,
          text=True,
          check=True,
      ).stdout
  )
  versions = {p["name"]: p["version"] for p in metadata["packages"]}
  missing = set(versions) - set(CRATES)
  if missing:
    sys.exit(f"Crates missing from the publishing order: {sorted(missing)}")

  # `assets/` is ignored by git but part of the d3-live package.
  if dry_run:
    # Packs and builds every crate against the others, which a per-crate dry
    # run can't do before they're on crates.io.
    _run(
        ["cargo", "publish", "--workspace", "--dry-run", "--allow-dirty"],
        cwd=CHART_LIVE,
    )
    return
  for name in CRATES:
    if _crate_published(name, versions[name]):
      print(f"{name} {versions[name]} is already published; skipping.")
      continue
    _cargo_publish(name)


def main() -> None:
  parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
  sub = parser.add_subparsers(dest="registry", required=True)
  npm = sub.add_parser("npm", help="Publish the npm packages.")
  npm.add_argument(
      "--version", required=True, help="The release version (X.Y.Z)."
  )
  npm.add_argument(
      "--tarballs",
      required=True,
      help="Directory with the release's aether-mcp tarballs.",
  )
  npm.add_argument("--dry-run", action="store_true")
  crates = sub.add_parser("crates", help="Publish the chart-live crates.")
  crates.add_argument("--dry-run", action="store_true")
  args = parser.parse_args()
  if args.registry == "npm":
    publish_npm(args.version, os.path.abspath(args.tarballs), args.dry_run)
  else:
    publish_crates(args.dry_run)


if __name__ == "__main__":
  main()
