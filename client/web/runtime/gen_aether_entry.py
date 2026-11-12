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

"""Generates a deterministic esbuild entry TypeScript file from aether_app_config.json.

Plugins are imported in the order of plugin_order.txt (next to src/), the
single source of truth the kernel and the SSR share. Each plugin registers
when its module evaluates, and the kernel runs every plugin hook in
registration order, so the import order written here *is* the runtime order.
"""

import json
import os
import pathlib
import sys

SKIP_PLUGINS = frozenset({
    "sandbox",
    "react_bridge",
    "media",
    "gestures",
    "virtual_list",
    "offline",
    "overlays",
    "experiments",
    "iframe",
    "canvas2d",
    "svg_motion",
    "text_fit",
    "transitions",
    "rich_text",
    "playback",
    "system",
    "rate_limit",
    "style_switch",
    "grpc",
    "notifications",
    "mcp_app_guest",
    "webmcp",
})


def read_plugin_order(path: pathlib.Path) -> list[str]:
  """Returns the names in plugin_order.txt, in order (comments stripped)."""
  names = []
  for line in path.read_text(encoding="utf-8").splitlines():
    name = line.split("#", 1)[0].strip()
    if name:
      names.append(name)
  return names


def order_plugins(names, order: list[str]) -> list[str]:
  """Sorts `names` by `order`; names not in it follow, alphabetically."""
  rank = {n: i for i, n in enumerate(order)}
  return sorted(set(names), key=lambda n: (rank.get(n, len(order)), n))


def _enabled(value) -> bool:
  if isinstance(value, dict):
    return value.get("load", True) not in (False, "off", "disabled")
  return (isinstance(value, bool) and value) or value == "lazy"


def _rel_import(target: pathlib.Path, entry_dir: pathlib.Path) -> str:
  rel = os.path.relpath(target, entry_dir).replace(os.sep, "/")
  return rel if rel.startswith(".") else "./" + rel


def main() -> None:
  if len(sys.argv) != 4:
    raise SystemExit(
        "Usage: gen_aether_entry <config.json> <aether.ts> <out_entry.ts>"
    )

  cfg_path = pathlib.Path(sys.argv[1])
  aether_ts = pathlib.Path(sys.argv[2])
  entry_path = pathlib.Path(sys.argv[3])

  src_dir = aether_ts.parent
  entry_dir = entry_path.parent
  order = read_plugin_order(src_dir.parent / "plugin_order.txt")

  with open(cfg_path, "r", encoding="utf-8") as f:
    cfg = json.load(f)

  sandbox_cfg = cfg.get("sandbox", {})
  sandbox_has_wildcard = any(
      v == "*" or (isinstance(v, list) and "*" in v)
      for v in (sandbox_cfg.values() if isinstance(sandbox_cfg, dict) else [])
  )

  plugins_cfg = cfg.get("web", {}).get("plugins") or cfg.get("plugins", {})
  enabled = [p for p, v in plugins_cfg.items() if _enabled(v)]
  # Bundled into this file: `true` plugins that are not built as separate lazy
  # chunks (`SKIP_PLUGINS`). `sandbox` is a lazy plugin preloaded only on
  # untrusted routes unless explicitly configured with `"bundle"`.
  bundled = [
      p
      for p, v in plugins_cfg.items()
      if isinstance(v, bool) and v and p not in SKIP_PLUGINS
  ]
  sb_val = plugins_cfg.get("sandbox", True)
  sb_bundle = sb_val == "bundle" or (
      isinstance(sb_val, dict) and sb_val.get("load") == "bundle"
  )
  if not sandbox_has_wildcard and _enabled(sb_val):
    if sb_bundle:
      bundled.append("sandbox")
    if "sandbox" not in enabled:
      enabled.append("sandbox")
  if "range_stream" not in plugins_cfg and any(
      p in bundled for p in ("actions", "rpc", "sse")
  ):
    bundled.append("range_stream")
    if "range_stream" not in enabled:
      enabled.append("range_stream")

  for p in sorted(set(enabled) - set(order)):
    print(
        f"gen_aether_entry: warning: plugin {p!r} is not in plugin_order.txt;"
        " it will run after every listed plugin",
        file=sys.stderr,
    )

  imports = [f'import "{_rel_import(src_dir / "aether.ts", entry_dir)}";']
  for plugin in order_plugins(bundled, order):
    p_file = src_dir / "plugins" / f"{plugin}.ts"
    if not p_file.is_file():
      continue
    rel = _rel_import(p_file, entry_dir)
    if plugin == "common":
      imports.append(f'import {{ initCommon }} from "{rel}";\ninitCommon();')
    else:
      imports.append(f'import "{rel}";')

  entry_path.parent.mkdir(parents=True, exist_ok=True)
  entry_path.write_text("\n".join(imports) + "\n", encoding="utf-8")


if __name__ == "__main__":
  main()
