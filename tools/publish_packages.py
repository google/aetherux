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

`npm` publishes every non-private package under chart_live/packages and the
`@aetherux/mcp` packages built from the release's MCP tarballs
(tools/package_npm.py). `crates` publishes the chart_live workspace's crates,
each after the workspace crates it depends on. A crate whose Cargo.toml has
`[package.metadata.publish]` ships an npm package's build output: the script
builds the package at `assets-package` and copies the files matching `assets`
into the crate's `assets/` first.

Both skip what the registry already has at this version, so a failed run can be
repeated, and `--dry-run` builds and packs everything without publishing.

The release workflow (.github/workflows/release.yml) publishes to npm and
crates.io using GitHub OIDC Trusted Publishing; a maintainer can still run it
by hand with `NPM_TOKEN` / `CARGO_REGISTRY_TOKEN` instead.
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
NPM_PACKAGES = os.path.join(CHART_LIVE, "packages")
EXTRA_NPM_PACKAGES = [os.path.join(ROOT, "client", "web", "host")]

# crates.io's answer when an account publishes new crates faster than it allows
# (a burst of five, then one every ten minutes).
_RATE_LIMITED = re.compile(r"try again after ([^.]+GMT)")


def _run(
    cmd: list[str], cwd: str = ROOT, env: dict[str, str] | None = None
) -> None:
  print("+", " ".join(cmd), flush=True)
  subprocess.run(cmd, cwd=cwd, env=env, check=True)


def _package_json(package: str) -> dict:
  with open(os.path.join(package, "package.json")) as f:
    return json.load(f)


def _npm_packages() -> list[str]:
  """The directories of publishable npm packages (chart_live + client/web/host)."""
  candidates = glob.glob(os.path.join(NPM_PACKAGES, "*", "package.json")) + [
      os.path.join(p, "package.json") for p in EXTRA_NPM_PACKAGES
  ]
  return sorted(
      os.path.dirname(p)
      for p in candidates
      if os.path.isfile(p) and not _package_json(os.path.dirname(p)).get("private")
  )


def _build_npm_package(package: str) -> None:
  """Runs the npm package's build script, if it has one."""
  if "build" not in _package_json(package).get("scripts", {}):
    return
  if not os.path.exists(os.path.join(package, "node_modules")):
    _run(["npm", "install", "--no-audit", "--no-fund"], cwd=package)
  _run(["npm", "run", "build"], cwd=package)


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
  """Publishes chart_live's and the @aetherux/mcp npm packages at `version`."""
  chart_live = _npm_packages()
  for package in chart_live:
    declared = _package_json(package)["version"]
    if declared != version:
      rel = os.path.relpath(package, ROOT)
      sys.exit(f"{rel}/package.json is at {declared}, not {version}")
  for package in chart_live:
    _build_npm_package(package)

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
    packages = chart_live + mcp

    env = _npm_env(work)
    publish = ["npm", "publish", "--access", "public"]
    if os.environ.get("GITHUB_ACTIONS") == "true":
      publish.append("--provenance")
    if dry_run:
      publish.append("--dry-run")
    for package in packages:
      name = _package_json(package)["name"]
      if _npm_published(name, version):
        print(f"{name}@{version} is already published; skipping.")
        continue
      _run(publish, cwd=package, env=env)


def _publishing_order(packages: list[dict]) -> list[dict]:
  """The workspace crates, each after the workspace crates it depends on."""
  by_name = {p["name"]: p for p in packages}
  order, done, visiting = [], set(), set()

  def visit(name: str) -> None:
    if name in done:
      return
    if name in visiting:
      sys.exit(f"Dependency cycle through crate {name}")
    visiting.add(name)
    for dep in by_name[name]["dependencies"]:
      # Dev-dependencies aren't part of a published crate.
      if dep["name"] in by_name and dep.get("kind") != "dev":
        visit(dep["name"])
    visiting.remove(name)
    done.add(name)
    order.append(by_name[name])

  for name in sorted(by_name):
    visit(name)
  return order


def _copy_assets(crate: dict) -> None:
  """Fills the crate's assets/ from the npm package its metadata names."""
  spec = (crate.get("metadata") or {}).get("publish")
  if not spec:
    return
  crate_dir = os.path.dirname(crate["manifest_path"])
  package = os.path.normpath(os.path.join(crate_dir, spec["assets-package"]))
  _build_npm_package(package)
  files = glob.glob(os.path.join(package, spec["assets"]))
  if not files:
    sys.exit(f"No {spec['assets']} in {package} for crate {crate['name']}")
  assets = os.path.join(crate_dir, "assets")
  os.makedirs(assets, exist_ok=True)
  for path in files:
    shutil.copy(path, assets)


def publish_crates(dry_run: bool) -> None:
  """Publishes the chart_live crates at their workspace versions."""
  metadata = json.loads(
      subprocess.run(
          ["cargo", "metadata", "--no-deps", "--format-version", "1"],
          cwd=CHART_LIVE,
          capture_output=True,
          text=True,
          check=True,
      ).stdout
  )
  crates = [
      p
      for p in _publishing_order(metadata["packages"])
      if p.get("publish") is None or p["publish"]
  ]
  # `assets/` is ignored by git but part of the crate's package.
  for crate in crates:
    _copy_assets(crate)

  if dry_run:
    # Packs and builds every crate against the others, which a per-crate dry
    # run can't do before they're on crates.io.
    _run(
        ["cargo", "publish", "--workspace", "--dry-run", "--allow-dirty"],
        cwd=CHART_LIVE,
    )
    return
  for crate in crates:
    name, version = crate["name"], crate["version"]
    if _crate_published(name, version):
      print(f"{name} {version} is already published; skipping.")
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
  crates = sub.add_parser("crates", help="Publish the chart_live crates.")
  crates.add_argument("--dry-run", action="store_true")
  args = parser.parse_args()
  if args.registry == "npm":
    publish_npm(args.version, os.path.abspath(args.tarballs), args.dry_run)
  else:
    publish_crates(args.dry_run)


if __name__ == "__main__":
  main()
