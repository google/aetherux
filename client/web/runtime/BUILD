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

# Bazel target for distributing AetherUX Zero-VDOM Web Client Assets cleanly.

load("@rules_python//python:defs.bzl", "py_binary")
load("@rules_rust//rust:defs.bzl", "rust_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "AGENTS.md",
    "README.md",
    "src/color_scheme.js",
    "src/reset.css",
    "src/aether-base.web.css",
    "src/aether-components.web.css",
    "src/aether-docs.web.css",
    "src/aether-camera.css",
    "src/aether-lightbox.css",
    "aether.d.ts",
    "ambient.d.ts",
    "tsconfig.json",
    # Read by //tools:run_web_runtime_test
    # (every path that applies a `style.*` binding must assign the CSSOM
    # property directly).
    "src/aether.ts",
    # Read by //conformance:server_commands_test.
    "src/plugins/actions.ts",
    "src/plugins/range_patching.ts",
    "src/plugins/state.ts",
])

# Canonical TypeScript surface installed into every scaffolded app by
# tools/scaffolder.py. Apps and templates must never carry their own copies;
# tools/testing/template_hygiene_test.py enforces that.
filegroup(
    name = "canonical_types",
    srcs = [
        "aether.d.ts",
        "ambient.d.ts",
        "tsconfig.json",
    ],
    visibility = ["//visibility:public"],
)

# Every runtime source, for the sink ratchet in
# //tools:run_web_runtime_test
# (test_web_runtime_sink_ledger), which compares the per-file count of
# script/HTML sinks against test/sink_ledger.json.
filegroup(
    name = "runtime_sources",
    srcs = glob(["src/**/*.ts"]),
)

exports_files(["test/sink_ledger.json"])

# The plugin evaluation / hydration order: read by gen_aether_entry.py, by the
# SSR (client/web/ssr, lazy-plugin modulepreload order) and checked by
# //tools:run_web_runtime_test.
exports_files(["plugin_order.txt"])

py_binary(
    name = "gen_aether_entry",
    srcs = ["gen_aether_entry.py"],
)

# Every runtime bundle that ships to a page is built in two modes, stamped out
# by the comprehensions below:
#   `<name>`       dev: console logging kept, `IS_DEV` on (dev-server polling).
#   `<name>_prod`  production: every `console.*` call and `debugger` statement
#                  dropped, `IS_DEV` off. Outputs live under dist_prod/.
# Benchmarks must measure the production bundles (:aether_web_assets_prod).
_BUILD_MODES = {
    "": {
        "dist": "dist",
        "flags": "--define:IS_DEV=true",
        "is_prod": "false",
    },
    "_prod": {
        "dist": "dist_prod",
        "flags": "--drop:console --drop:debugger --define:IS_DEV=false",
        "is_prod": "true",
    },
}

# The sandbox frame loads the runner by a content-tagged URL (see
# :compile_sandbox_runner); the tag must match SANDBOX_RUNNER_FILE in
# :generate_embedded_web_assets, which computes it the same way.
_RUNNER_TAG_CMD = "RUNNER_TAG=$$(cksum < $(execpath :compile_sandbox_runner@SFX@) | awk '{printf \"%08x\", $$1}')"

[genrule(
    name = "compile_aether_ts" + sfx,
    # `media_query.ts` is deliberately excluded. It is a standalone script that
    # client/web/ssr inlines only into pages that use a media query or read a
    # viewport dimension; bundling it here would ship it to every page and
    # defeat that gating. See :compile_media_query_script below.
    srcs = glob(
        ["src/**/*.ts"],
        exclude = [
            "src/media_query.ts",
            "src/sw.ts",
        ],
    ) + [
        "plugin_order.txt",
        ":compile_sandbox_runner" + sfx,
        "//apps/aetherux:aether_app_config.json",
    ],
    outs = [
        mode["dist"] + "/aether.latest.js",
    ],
    cmd = """
mkdir -p $(@D) && \\
@RUNNER_TAG_CMD@ && \\
$(execpath :gen_aether_entry) $(execpath //apps/aetherux:aether_app_config.json) $(execpath src/aether.ts) $(@D)/_entry_aether.ts && \\
$(execpath //third_party/golang/esbuild/cmd/esbuild) $(@D)/_entry_aether.ts --bundle --preserve-symlinks --loader:.ts=ts --loader:.tsx=tsx --minify --legal-comments=none @FLAGS@ "--define:SANDBOX_RUNNER_URL=\\"/_aether/scripts/sandbox_runner.$$RUNNER_TAG.js\\"" --target=es2020 --external:react --external:react-dom --outfile=$@ && \\
rm -f $(@D)/_entry_aether.ts
""".replace("@RUNNER_TAG_CMD@", _RUNNER_TAG_CMD).replace("@SFX@", sfx).replace(
        "@FLAGS@",
        mode["flags"],
    ),
    tools = [
        ":gen_aether_entry",
        "//third_party/golang/esbuild/cmd/esbuild",
    ],
) for sfx, mode in _BUILD_MODES.items()]

# ---------------------------------------------------------------------------
# Runtime specs (test/): type-checked, bundled with esbuild and run under
# jasmine (+ jsdom for the booted-page tier) by tools/testing/run_web_specs.py
# via `bin/aether test web`. There is deliberately no bazel target for them:
# this BUILD file is shipped verbatim to the open-source tree, whose WORKSPACE
# provides no node toolchain, and the monorepo's TypeScript rules cannot be
# used here yet (tsc is restricted; ts_library would apply conformance rules
# the runtime does not pass). The bazel-side coverage of the runtime is the
# sink ledger above and the SSR goldens in client/web/ssr.
# ---------------------------------------------------------------------------

# Standalone head script inlined by client/web/ssr into pages that use a media
# query or read a viewport dimension. An IIFE rather than an ESM chunk because
# it is injected as inline <script> text, not imported.
genrule(
    name = "compile_media_query_script",
    srcs = ["src/media_query.ts"],
    outs = [
        "dist/media_query.js",
    ],
    cmd = """
mkdir -p $(@D)/dist && \\
$(execpath //third_party/golang/esbuild/cmd/esbuild) $(execpath src/media_query.ts) --bundle --format=iife --preserve-symlinks --loader:.ts=ts --minify --legal-comments=none --target=es2020 --outfile=$@
""",
    tools = [
        "//third_party/golang/esbuild/cmd/esbuild",
    ],
)

# The synchronous FOUC-prevention head script, inlined by client/web/ssr into
# every page that enables `framework_styles.color_scheme`. Minified here so the
# pages carry ~1.4 KB instead of the ~2.4 KB commented source. Not bundled or
# wrapped: SSR prefixes it with `window.__AE_DEFAULT_THEME__=...;`, so it must
# stay a plain classic script (`--tsconfig-raw={}` keeps esbuild from adding a
# "use strict" prologue from tsconfig.json's `strict`).
genrule(
    name = "compile_color_scheme_script",
    srcs = ["src/color_scheme.js"],
    outs = [
        "dist/color_scheme.js",
    ],
    cmd = """
mkdir -p $(@D)/dist && \\
$(execpath //third_party/golang/esbuild/cmd/esbuild) $(execpath src/color_scheme.js) --minify --legal-comments=none --target=es2020 --tsconfig-raw={} --outfile=$@
""",
    tools = [
        "//third_party/golang/esbuild/cmd/esbuild",
    ],
)

# The sandbox frame's runner. The frame is an opaque-origin srcdoc document
# that inherits the page's Content Security Policy, so its code cannot be an
# inline script (the page could not know its hash); it is this static,
# same-origin classic script instead, served at
# /_aether/scripts/sandbox_runner.<tag>.js (and unhashed).
[genrule(
    name = "compile_sandbox_runner" + sfx,
    srcs = [
        "src/sandbox_runner.ts",
        "src/canvas2d_codec.ts",
        "src/constants.ts",
        "src/i18n_format.ts",
        "src/trusted_types.ts",
    ],
    outs = [
        mode["dist"] + "/sandbox_runner.js",
    ],
    cmd = """
mkdir -p $(@D) && \\
$(execpath //third_party/golang/esbuild/cmd/esbuild) $(execpath src/sandbox_runner.ts) --bundle --format=iife --preserve-symlinks --loader:.ts=ts --minify --legal-comments=none @FLAGS@ --target=es2020 --outfile=$@
""".replace(
        "@FLAGS@",
        mode["flags"],
    ),
    tools = [
        "//third_party/golang/esbuild/cmd/esbuild",
    ],
) for sfx, mode in _BUILD_MODES.items()]

# Lazy ESM plugin chunks: name -> (sources, extra esbuild flags). Each becomes
# :compile_<name>_plugin (dev) and :compile_<name>_plugin_prod.
_ESM_PLUGINS = {
    "react_bridge": (
        [
            "src/plugins/react_bridge.ts",
            "src/constants.ts",
        ],
        "--loader:.tsx=tsx --external:react --external:react-dom --external:react-dom/client",
    ),
    "overlays": (
        [
            "src/plugins/overlays.ts",
            "src/constants.ts",
            "src/trusted_types.ts",
        ],
        "--loader:.tsx=tsx",
    ),
    "media": (
        [
            "src/plugins/media.ts",
            "src/constants.ts",
            "src/media_session.ts",
        ],
        "--loader:.tsx=tsx",
    ),
    "iframe": (
        [
            "src/plugins/iframe.ts",
            "src/constants.ts",
            "src/suspense.ts",
            "src/trusted_types.ts",
        ],
        "--loader:.tsx=tsx",
    ),
    "gestures": (
        [
            "src/plugins/gestures.ts",
            "src/plugins/common.ts",
            "src/constants.ts",
            "src/i18n_format.ts",
        ],
        "--loader:.tsx=tsx",
    ),
    "offline": (
        [
            "src/plugins/offline.ts",
            "src/plugins/common.ts",
            "src/plugins/route_document.ts",
            "src/constants.ts",
            "src/i18n_format.ts",
            "src/sw_offline.ts",
            "src/sw_url.ts",
            "src/trusted_types.ts",
        ],
        "--loader:.tsx=tsx",
    ),
    # Lazy plugins that gen_aether_entry.py keeps out of the main bundle
    # (SKIP_PLUGINS) and SSR loads only on routes that need them.
    "virtual_list": (
        [
            "src/plugins/virtual_list.ts",
            "src/constants.ts",
        ],
        "",
    ),
    "experiments": (
        [
            "src/plugins/experiments.ts",
        ],
        "",
    ),
    "canvas2d": (
        [
            "src/plugins/canvas2d.ts",
            "src/canvas2d_codec.ts",
            "src/constants.ts",
        ],
        "",
    ),
    # Lazy chunk for an <svg> whose only motion is native SMIL (ae-smil):
    # restarts it at hydration and pauses it offscreen or under reduced motion,
    # without the canvas2d chunk.
    "svg_motion": (
        [
            "src/plugins/svg_motion.ts",
            "src/constants.ts",
        ],
        "",
    ),
    # Lazy chunk for text cuts and font sizing CSS can't express (ae-fit):
    # start / middle / word truncation, custom indicators, auto-size.
    "text_fit": (
        [
            "src/plugins/text_fit.ts",
            "src/constants.ts",
        ],
        "",
    ),
    # Lazy chunk for gRPC-Web server actions (endpoints with `"web": "grpc"`):
    # FormData encoding, gRPC-Web framing and ActionResponse decoding.
    # Preloaded only on pages with such an action, so HTTP+JSON apps never
    # download it.
    # Lazy chunk for mount / unmount / layout transitions (ae-tx,
    # ae-tx-complete): the kernel reaches it through its beforeUpdate /
    # afterUpdate / afterState hooks.
    "transitions": (
        [
            "src/plugins/transitions.ts",
            "src/constants.ts",
        ],
        "",
    ),
    # Lazy chunk for rich text the runtime re-renders: bound styled runs
    # (ae-runs), dynamic attributed strings and their taps (ae-cmdref).
    "rich_text": (
        [
            "src/plugins/rich_text.ts",
            "src/attr_spec.ts",
            "src/attributed.ts",
            "src/constants.ts",
            "src/style_switch.ts",
        ],
        "",
    ),
    # Lazy chunk publishing the shared playback model (`Aether.playback`) for
    # native view packages that declare `"playback": true`.
    "playback": (
        [
            "src/plugins/playback.ts",
            "src/playback.ts",
        ],
        "",
    ),
    # Lazy chunk for the reactive `sys.theme` / `sys.contrast` / `sys.os`
    # keys and their document mirror.
    "system": (
        [
            "src/plugins/system.ts",
            "src/constants.ts",
        ],
        "",
    ),
    # Lazy chunk for `ae-debounce` / `ae-throttle` (`Aether.runRateLimited`).
    "rate_limit": (
        [
            "src/plugins/rate_limit.ts",
            "src/constants.ts",
        ],
        "",
    ),
    # Lazy chunk for style cases (`ae-sw`) and `Aether.toggleClass`.
    "style_switch": (
        [
            "src/plugins/style_switch.ts",
            "src/style_switch.ts",
        ],
        "",
    ),
    "grpc": (
        [
            "src/plugins/grpc.ts",
            "src/plugins/common.ts",
            "src/constants.ts",
            "src/i18n_format.ts",
        ],
        "",
    ),
    "i18n": (
        [
            "src/plugins/i18n.ts",
            "src/plugins/common.ts",
            "src/constants.ts",
            "src/i18n_format.ts",
        ],
        "",
    ),
    "notifications": (
        [
            "src/plugins/notifications.ts",
            "src/notifications_routing.ts",
            "src/constants.ts",
            "src/sw_url.ts",
            "src/trusted_types.ts",
        ],
        "",
    ),
    # Lazy chunk for agent tools (`useTool`): WebMCP registration of the
    # screen's tool table (`data-ae-tools`), loaded only on screens with tools.
    "webmcp": (
        [
            "src/plugins/webmcp.ts",
            "src/constants.ts",
        ],
        "",
    ),
}

[genrule(
    name = "compile_%s_plugin%s" % (plugin, sfx),
    srcs = plugin_srcs,
    outs = [
        "%s/plugins/%s.js" % (
            mode["dist"],
            plugin,
        ),
    ],
    cmd = """
mkdir -p $(@D) && \\
$(execpath //third_party/golang/esbuild/cmd/esbuild) $(execpath @ENTRY@) --bundle --format=esm --preserve-symlinks --loader:.ts=ts @EXTRA@ --minify --legal-comments=none @FLAGS@ --target=es2020 --outfile=$@
""".replace(
        "@ENTRY@",
        plugin_srcs[0],
    ).replace("@EXTRA@", extra).replace(
        "@FLAGS@",
        mode["flags"],
    ),
    tools = [
        "//third_party/golang/esbuild/cmd/esbuild",
    ],
) for plugin, (plugin_srcs, extra) in _ESM_PLUGINS.items() for sfx, mode in _BUILD_MODES.items()]

[genrule(
    name = "compile_sandbox_plugin" + sfx,
    srcs = [
        "src/plugins/sandbox.ts",
        "src/plugins/common.ts",
        "src/constants.ts",
        "src/i18n_format.ts",
        "src/trusted_types.ts",
        ":compile_sandbox_runner" + sfx,
    ],
    outs = [
        mode["dist"] + "/plugins/sandbox.js",
    ],
    cmd = """
mkdir -p $(@D) && \\
@RUNNER_TAG_CMD@ && \\
$(execpath //third_party/golang/esbuild/cmd/esbuild) $(execpath src/plugins/sandbox.ts) --bundle --format=esm --preserve-symlinks --loader:.ts=ts --minify --legal-comments=none @FLAGS@ "--define:SANDBOX_RUNNER_URL=\\"/_aether/scripts/sandbox_runner.$$RUNNER_TAG.js\\"" --target=es2020 --outfile=$@
""".replace("@RUNNER_TAG_CMD@", _RUNNER_TAG_CMD).replace("@SFX@", sfx).replace(
        "@FLAGS@",
        mode["flags"],
    ),
    tools = [
        "//third_party/golang/esbuild/cmd/esbuild",
    ],
) for sfx, mode in _BUILD_MODES.items()]

# Minimal, Workbox-free push notification (and, registered with `?offline=1`,
# offline cold-start) Service Worker served at `/_aether/sw.js` with
# `Service-Worker-Allowed: /`.
[genrule(
    name = "compile_mcp_app_guest" + sfx,
    srcs = [
        "src/plugins/mcp_app_guest.ts",
    ],
    outs = [
        mode["dist"] + "/plugins/mcp_app_guest.js",
    ],
    cmd = """
mkdir -p $(@D) && \\
$(execpath //third_party/golang/esbuild/cmd/esbuild) $(execpath src/plugins/mcp_app_guest.ts) --bundle --format=iife --preserve-symlinks --loader:.ts=ts --minify --legal-comments=none @FLAGS@ --target=es2020 --outfile=$@
""".replace(
        "@FLAGS@",
        mode["flags"],
    ),
    tools = [
        "//third_party/golang/esbuild/cmd/esbuild",
    ],
) for sfx, mode in _BUILD_MODES.items()]

[genrule(
    name = "compile_service_worker" + sfx,
    srcs = [
        "src/sw.ts",
        "src/notifications_routing.ts",
        "src/sw_offline.ts",
    ],
    outs = [
        mode["dist"] + "/sw.js",
    ],
    cmd = """
mkdir -p $(@D) && \\
$(execpath //third_party/golang/esbuild/cmd/esbuild) $(execpath src/sw.ts) --bundle --format=iife --preserve-symlinks --loader:.ts=ts --minify --legal-comments=none @FLAGS@ --target=es2020 --outfile=$@
""".replace(
        "@FLAGS@",
        mode["flags"],
    ),
    tools = [
        "//third_party/golang/esbuild/cmd/esbuild",
    ],
) for sfx, mode in _BUILD_MODES.items()]

filegroup(
    name = "inlined_assets",
    srcs = [
        "src/aether-base.web.css",
        "src/aether-camera.css",
        "src/aether-components.web.css",
        "src/aether-docs.web.css",
        "src/aether-lightbox.css",
        "src/reset.css",
        ":compile_aether_ts",
        ":compile_canvas2d_plugin",
        ":compile_color_scheme_script",
        ":compile_experiments_plugin",
        ":compile_gestures_plugin",
        ":compile_grpc_plugin",
        ":compile_i18n_plugin",
        ":compile_iframe_plugin",
        ":compile_mcp_app_guest",
        ":compile_media_plugin",
        ":compile_notifications_plugin",
        ":compile_offline_plugin",
        ":compile_overlays_plugin",
        ":compile_playback_plugin",
        ":compile_rate_limit_plugin",
        ":compile_react_bridge_plugin",
        ":compile_rich_text_plugin",
        ":compile_sandbox_plugin",
        ":compile_sandbox_runner",
        ":compile_service_worker",
        ":compile_style_switch_plugin",
        ":compile_svg_motion_plugin",
        ":compile_system_plugin",
        ":compile_text_fit_plugin",
        ":compile_transitions_plugin",
        ":compile_virtual_list_plugin",
        ":compile_webmcp_plugin",
        "//core:styles",
    ],
)

# `aether_web_assets` embeds the dev bundles; `aether_web_assets_prod` the
# production ones (same API, plus `IS_PRODUCTION_BUNDLE`).
[rust_library(
    name = "aether_web_assets" + sfx,
    srcs = [":generate_embedded_web_assets" + sfx],
    edition = "2021",
) for sfx in _BUILD_MODES]

[genrule(
    name = "generate_embedded_web_assets" + sfx,
    srcs = [
        ":compile_aether_ts" + sfx,
        ":compile_react_bridge_plugin" + sfx,
        ":compile_overlays_plugin" + sfx,
        ":compile_media_plugin" + sfx,
        ":compile_iframe_plugin" + sfx,
        ":compile_gestures_plugin" + sfx,
        ":compile_offline_plugin" + sfx,
        ":compile_virtual_list_plugin" + sfx,
        ":compile_experiments_plugin" + sfx,
        ":compile_sandbox_plugin" + sfx,
        ":compile_canvas2d_plugin" + sfx,
        ":compile_svg_motion_plugin" + sfx,
        ":compile_text_fit_plugin" + sfx,
        ":compile_transitions_plugin" + sfx,
        ":compile_rich_text_plugin" + sfx,
        ":compile_playback_plugin" + sfx,
        ":compile_system_plugin" + sfx,
        ":compile_rate_limit_plugin" + sfx,
        ":compile_style_switch_plugin" + sfx,
        ":compile_grpc_plugin" + sfx,
        ":compile_i18n_plugin" + sfx,
        ":compile_notifications_plugin" + sfx,
        ":compile_webmcp_plugin" + sfx,
        ":compile_mcp_app_guest" + sfx,
        ":compile_sandbox_runner" + sfx,
        ":compile_service_worker" + sfx,
        "src/aether-base.web.css",
        "src/aether-components.web.css",
        "src/aether-docs.web.css",
        "src/aether-camera.css",
        "src/aether-lightbox.css",
    ],
    outs = ["src/embedded_web_assets" + sfx + ".rs"],
    cmd = """
echo "// Auto-generated embedded web assets" > $@
echo "" >> $@
echo "/// Whether these are the production bundles (console and debugger stripped, IS_DEV off)." >> $@
echo "pub const IS_PRODUCTION_BUNDLE: bool = @IS_PROD@;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_AETHER_LATEST_JS: &str = r####\\"" >> $@
cat $(execpath :compile_aether_ts@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_REACT_BRIDGE_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_react_bridge_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_OVERLAYS_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_overlays_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_MEDIA_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_media_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_IFRAME_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_iframe_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_GESTURES_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_gestures_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_OFFLINE_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_offline_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_VIRTUAL_LIST_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_virtual_list_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_EXPERIMENTS_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_experiments_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_SANDBOX_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_sandbox_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_CANVAS2D_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_canvas2d_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_SVG_MOTION_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_svg_motion_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_TEXT_FIT_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_text_fit_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_TRANSITIONS_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_transitions_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_RICH_TEXT_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_rich_text_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_PLAYBACK_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_playback_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_SYSTEM_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_system_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_RATE_LIMIT_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_rate_limit_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_STYLE_SWITCH_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_style_switch_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_GRPC_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_grpc_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_I18N_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_i18n_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_NOTIFICATIONS_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_notifications_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_WEBMCP_PLUGIN_JS: &str = r####\\"" >> $@
cat $(execpath :compile_webmcp_plugin@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_MCP_APP_GUEST_JS: &str = r####\\"" >> $@
cat $(execpath :compile_mcp_app_guest@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_SW_JS: &str = r####\\"" >> $@
cat $(execpath :compile_service_worker@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_SANDBOX_RUNNER_JS: &str = r####\\"" >> $@
cat $(execpath :compile_sandbox_runner@SFX@) >> $@
echo "\\"####;" >> $@
echo "" >> $@
echo "/// File name the runtime loads the sandbox runner by (see :compile_aether_ts)." >> $@
echo "pub const SANDBOX_RUNNER_FILE: &str = \\"sandbox_runner.$$(cksum < $(execpath :compile_sandbox_runner@SFX@) | awk '{printf "%08x", $$1}').js\\";" >> $@
echo "" >> $@

echo "pub const EMBEDDED_AETHER_WEB_CSS: &str = r####\\"" >> $@
cat $(execpath src/aether-base.web.css) >> $@
cat $(execpath src/aether-components.web.css) >> $@
cat $(execpath src/aether-docs.web.css) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_AETHER_CAMERA_CSS: &str = r####\\"" >> $@
cat $(execpath src/aether-camera.css) >> $@
echo "\\"####;" >> $@
echo "" >> $@

echo "pub const EMBEDDED_AETHER_LIGHTBOX_CSS: &str = r####\\"" >> $@
cat $(execpath src/aether-lightbox.css) >> $@
echo "\\"####;" >> $@
echo "" >> $@

cat << 'EOF' >> $@

pub fn get_embedded_web_asset(path: &str) -> Option<(&'static str, &'static str)> {
    let clean = path.trim_start_matches('/');
    let stripped = clean.strip_prefix("_aether/scripts/").unwrap_or(clean);
    let stripped = stripped.strip_prefix("scripts/").unwrap_or(stripped);
    let stripped = stripped.strip_prefix("_aether/styles/").unwrap_or(stripped);
    let stripped = stripped.strip_prefix("styles/").unwrap_or(stripped);

    if let Some(rest) = stripped.strip_prefix("plugins/") {
        if let Some(file_part) = rest.strip_suffix(".js") {
            let plugin_name = file_part.split('.').next().unwrap_or(file_part);
            match plugin_name {
                "react_bridge" => return Some((EMBEDDED_REACT_BRIDGE_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "overlays" => return Some((EMBEDDED_OVERLAYS_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "media" => return Some((EMBEDDED_MEDIA_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "iframe" => return Some((EMBEDDED_IFRAME_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "gestures" => return Some((EMBEDDED_GESTURES_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "offline" => return Some((EMBEDDED_OFFLINE_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "virtual_list" => return Some((EMBEDDED_VIRTUAL_LIST_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "experiments" => return Some((EMBEDDED_EXPERIMENTS_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "sandbox" => return Some((EMBEDDED_SANDBOX_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "canvas2d" => return Some((EMBEDDED_CANVAS2D_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "svg_motion" => return Some((EMBEDDED_SVG_MOTION_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "text_fit" => return Some((EMBEDDED_TEXT_FIT_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "transitions" => return Some((EMBEDDED_TRANSITIONS_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "rich_text" => return Some((EMBEDDED_RICH_TEXT_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "playback" => return Some((EMBEDDED_PLAYBACK_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "system" => return Some((EMBEDDED_SYSTEM_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "rate_limit" => return Some((EMBEDDED_RATE_LIMIT_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "style_switch" => return Some((EMBEDDED_STYLE_SWITCH_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "grpc" => return Some((EMBEDDED_GRPC_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "i18n" => return Some((EMBEDDED_I18N_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "notifications" => return Some((EMBEDDED_NOTIFICATIONS_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "webmcp" => return Some((EMBEDDED_WEBMCP_PLUGIN_JS, "application/javascript; charset=utf-8")),
                "mcp_app_guest" => return Some((EMBEDDED_MCP_APP_GUEST_JS, "application/javascript; charset=utf-8")),
                _ => {}
            }
        }
    }

    if stripped.starts_with("sandbox_runner.") && stripped.ends_with(".js") {
        return Some((EMBEDDED_SANDBOX_RUNNER_JS, "application/javascript; charset=utf-8"));
    }

    if stripped.starts_with("aether.") && stripped.ends_with(".js") {
        return Some((EMBEDDED_AETHER_LATEST_JS, "application/javascript; charset=utf-8"));
    }

    match clean {
        "_aether/sw.js" | "sw.js" => {
            Some((EMBEDDED_SW_JS, "application/javascript; charset=utf-8"))
        }
        "_aether/scripts/aether.latest.js" | "scripts/aether.latest.js" | "aether.latest.js" => {
            Some((EMBEDDED_AETHER_LATEST_JS, "application/javascript; charset=utf-8"))
        }
        "_aether/styles/aether-camera.css" | "styles/aether-camera.css" | "aether-camera.css" => {
            Some((EMBEDDED_AETHER_CAMERA_CSS, "text/css; charset=utf-8"))
        }
        "_aether/styles/aether-lightbox.css" | "styles/aether-lightbox.css" | "aether-lightbox.css" => {
            Some((EMBEDDED_AETHER_LIGHTBOX_CSS, "text/css; charset=utf-8"))
        }
        "_aether/styles/aether.web.css" | "styles/aether.web.css" | "_aether/aether.web.css" | "aether.web.css" => {
            Some((EMBEDDED_AETHER_WEB_CSS, "text/css; charset=utf-8"))
        }
        _ => match stripped {
            "aether.latest.js" => Some((EMBEDDED_AETHER_LATEST_JS, "application/javascript; charset=utf-8")),
            "aether-camera.css" => Some((EMBEDDED_AETHER_CAMERA_CSS, "text/css; charset=utf-8")),
            "aether-lightbox.css" => Some((EMBEDDED_AETHER_LIGHTBOX_CSS, "text/css; charset=utf-8")),
            "aether.web.css" => Some((EMBEDDED_AETHER_WEB_CSS, "text/css; charset=utf-8")),
            _ => None,
        },
    }
}
EOF
""".replace("@SFX@", sfx).replace(
        "@IS_PROD@",
        mode["is_prod"],
    ),
) for sfx, mode in _BUILD_MODES.items()]
