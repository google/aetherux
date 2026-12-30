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

"""Type-checks and runs the web runtime specs (`bin/aether test web`, open source).

Three steps, each a hard failure:

  1. `tsc --noEmit -p client/web/runtime/tsconfig.test.json` -- the runtime
     sources and the specs under `strict`. esbuild only strips types, so this
     is the only place a type error is ever reported.
  2. esbuild bundles the runtime exactly like the build does (the entry from
     `aether_runtime_builder`, the same flags) and bundles the specs for node.
  3. node client/web/runtime/test/run_specs.js runs jasmine over the spec
     bundle: the DOM-free tier and, under jsdom, real SSR golden pages booted
     with the bundle from step 2.

Tools come from client/web/runtime/node_modules (see its package.json: run
`npm install` there once), or from $PATH; `ESBUILD_BIN` is honoured like the
rest of bin/aether. This driver is the only runner for the specs: there is no
bazel target for them (client/web/runtime/BUILD explains why).
"""

import os
import shutil
import subprocess
import sys
import tempfile

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", ".."))
_RUNTIME_DIR = os.path.join(_PROJECT_ROOT, "client", "web", "runtime")
# `AETHER_WEB_NODE_MODULES` names an out-of-tree node_modules directory (for a
# read-only or network checkout where `npm install` cannot write next to the
# sources); its `.bin` and `@types` are used exactly like the in-tree ones.
_NODE_MODULES = os.environ.get("AETHER_WEB_NODE_MODULES") or os.path.join(_RUNTIME_DIR, "node_modules")
# The preview runtime's config: the full runtime the SSR goldens render with.
_APP_CONFIG = os.path.join(_RUNTIME_DIR, "preview_app_config.json")
_SSR_GOLDENS = os.path.join(_PROJECT_ROOT, "client", "web", "ssr", "testdata", "golden")
_TESTDATA = os.path.join(_PROJECT_ROOT, "tools", "testing", "testdata")
# The cross-platform conformance corpora (state_semantics_corpus.json).
_CONFORMANCE_TESTDATA = os.path.join(_PROJECT_ROOT, "conformance", "testdata")

# Mirrors the `compile_preview_runtime` genrule in client/web/runtime/BUILD.
_RUNTIME_ESBUILD_FLAGS = [
    "--bundle", "--preserve-symlinks", "--loader:.ts=ts", "--loader:.tsx=tsx",
    "--minify", "--define:IS_DEV=true", "--define:ALL_ROUTES_TRUSTED=false", "--target=es2020",
    "--external:react", "--external:react-dom",
]
_SPEC_ESBUILD_FLAGS = [
    "--bundle", "--preserve-symlinks", "--loader:.ts=ts", "--platform=node",
    "--format=cjs", "--target=es2020", "--external:jsdom", "--external:jasmine",
]


def _tool(name, env_var=None):
    """Finds a tool: $ENV_VAR, then the runtime's node_modules/.bin, then $PATH."""
    if env_var and os.environ.get(env_var):
        return os.environ[env_var]
    local = os.path.join(_NODE_MODULES, ".bin", name)
    if os.access(local, os.X_OK):
        return local
    found = shutil.which(name)
    if found:
        return found
    raise SystemExit(
        f"❌ `{name}` not found. Run `npm install` in client/web/runtime (its package.json "
        f"lists it), or put it on $PATH" + (f", or set ${env_var}" if env_var else "") + "."
    )


def _runtime_builder():
  """Finds aether_runtime_builder: $AETHER_RUNTIME_BUILDER, or the build output."""
  if os.environ.get("AETHER_RUNTIME_BUILDER"):
    return os.environ["AETHER_RUNTIME_BUILDER"]
  out_roots = [
      os.environ.get("AETHER_OUT_ROOT"),
      os.path.join(_PROJECT_ROOT, "bazel-bin"),
  ]
  for root in filter(None, out_roots):
    path = os.path.join(
        root, "client", "web", "runtime", "plan", "aether_runtime_builder"
    )
    if os.access(path, os.X_OK):
      return path
  raise SystemExit(
      "❌ `aether_runtime_builder` not found. Build"
      " //client/web/runtime/plan:aether_runtime_builder (bin/aether does), or"
      " set $AETHER_RUNTIME_BUILDER."
  )


def _run(label, cmd, **kwargs):
    print(f"▶ {label}: {' '.join(os.path.basename(c) if i == 0 else c for i, c in enumerate(cmd))}")
    proc = subprocess.run(cmd, **kwargs)
    if proc.returncode != 0:
        raise SystemExit(f"❌ {label} failed (exit {proc.returncode}).")


def main(argv):
  node = _tool("node")
  tsc = _tool("tsc")
  esbuild = _tool("esbuild", "ESBUILD_BIN")

  env = dict(os.environ)
  if os.path.isdir(_NODE_MODULES):
    env["NODE_PATH"] = _NODE_MODULES + (os.pathsep + env["NODE_PATH"] if env.get("NODE_PATH") else "")

  # 1. Types. An out-of-tree node_modules is not on tsc's upward lookup
  # path, so its @types are named explicitly.
  tsc_cmd = [tsc, "--noEmit", "-p", os.path.join(_RUNTIME_DIR, "tsconfig.test.json")]
  external_types = os.path.join(_NODE_MODULES, "@types")
  if os.environ.get("AETHER_WEB_NODE_MODULES") and os.path.isdir(external_types):
    tsc_cmd += ["--typeRoots", external_types]
  _run("tsc --noEmit (strict, sources + specs)", tsc_cmd, cwd=_RUNTIME_DIR)

  with tempfile.TemporaryDirectory(prefix="aether_web_specs_") as tmp:
    # 2. Bundles. The entry is generated in `tmp` (aether_runtime_builder emits
    # relative imports back to _RUNTIME_DIR/src) so the source tree stays clean.
    entry = os.path.join(tmp, "_spec_entry_aether.ts")
    runtime_js = os.path.join(tmp, "aether.latest.js")
    sandbox_plugin_js = os.path.join(  # pylint: disable=bad-indentation
            tmp, "plugins", "sandbox.js"
        )
    os.makedirs(  # pylint: disable=bad-indentation
            os.path.dirname(sandbox_plugin_js), exist_ok=True
        )
    specs_js = os.path.join(tmp, "specs.bundle.js")
    try:
      _run(
          "generate runtime entry",
          [
              _runtime_builder(), "entry", "--config", _APP_CONFIG,
              "--src", os.path.join(_RUNTIME_DIR, "src"), "--out", entry,
          ],
      )
      _run("esbuild runtime bundle",
                 [esbuild, entry] + _RUNTIME_ESBUILD_FLAGS + [f"--outfile={runtime_js}", "--log-level=warning"],
                 cwd=_RUNTIME_DIR)
      # Lazy chunks the booted-page specs preload (harness.ts evaluates
      # plugins/<name>.js for each modulepreload link a golden has).
      for lazy in (  # pylint: disable=bad-indentation
          "sandbox",
          "canvas2d",
          "svg_motion",
          "text_fit",
          "transitions",
          "rich_text",
          "playback",
          "system",
          "rate_limit",
          "style_switch",
          "virtual_list",
          "i18n",
          "notifications",
          "overlays",
          "webmcp",
      ):
        _run(
            f"esbuild {lazy} plugin bundle",
            [
                esbuild,
                os.path.join(_RUNTIME_DIR, "src", "plugins", f"{lazy}.ts"),
            ]
            + _RUNTIME_ESBUILD_FLAGS
            + [
                "--outfile="
                + os.path.join(
                    os.path.dirname(sandbox_plugin_js), f"{lazy}.js"
                ),
                "--log-level=warning",
            ],
            cwd=_RUNTIME_DIR,
        )
    finally:
      if os.path.exists(entry):
        os.remove(entry)
    _run(
        "esbuild sandbox runner bundle",
        [esbuild, os.path.join(_RUNTIME_DIR, "src", "sandbox_runner.ts")]
        + ["--bundle", "--preserve-symlinks", "--loader:.ts=ts", "--format=iife",
           "--minify", "--legal-comments=none", "--define:IS_DEV=true",
           "--define:ALL_ROUTES_TRUSTED=false", "--target=es2020",
           f"--outfile={os.path.join(tmp, 'sandbox_runner.js')}",
           "--log-level=warning"],
        cwd=_RUNTIME_DIR,
    )
    _run(
        "esbuild spec bundle",
        [esbuild, os.path.join(_RUNTIME_DIR, "test", "specs", "entry.ts")]
        + _SPEC_ESBUILD_FLAGS
        + [f"--outfile={specs_js}", "--log-level=warning"],
        cwd=_RUNTIME_DIR,
    )

    # 3. Specs.
    _run("jasmine specs",
             [node, os.path.join(_RUNTIME_DIR, "test", "run_specs.js"),
              f"--specs={specs_js}", f"--runtime={runtime_js}", f"--goldens={_SSR_GOLDENS}",
              f"--testdata={_TESTDATA}", f"--conformance={_CONFORMANCE_TESTDATA}", "--tier=all"]
             + list(argv),
             cwd=_RUNTIME_DIR, env=env)
  print("\n🏆 Web runtime types and specs: ALL PASSED.")


if __name__ == "__main__":
    main(sys.argv[1:])
