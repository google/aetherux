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

"""Starlark build rules for AetherUX applications."""

load("//build_defs:cc.bzl", "CcInfo", "find_cc_toolchain", "use_cc_toolchain")
load("//build_defs:config.bzl", "OPEN_SOURCE")
load("//native_views:providers.bzl", "AetherNativeViewVendorInfo")

# Build-time CLI crates transitively attached to UniFFI (//deps/rust:uniffi) via its
# `bindgen`/`cli`/`tokio` features; never referenced by `uniffi::setup_scaffolding!`
# at runtime, so omitting them keeps ~15 MB of dead host-CLI objects out of the
# shipped `.a` archives.
_BUILD_TIME_ARCHIVE_PREFIXES = (
    "libuniffi_bindgen-",
    "libuniffi_pipeline-",
    "libuniffi_meta-",
    "libuniffi_testing-",
    "libuniffi_udl-",
    "libweedle-",
    "libgoblin-",
    "libclap-",
    "libclap_builder-",
    "libclap_lex-",
    "libanstyle-",
    "libcamino-",
    "libfs_err-",
    "libaskama",
    "libtoml-",
    "libtoml_",
    "libcargo_metadata-",
    "libtokio-",
    "libmio-",
    "libtest-",
)

def _is_build_time_only_archive(basename):
    for prefix in _BUILD_TIME_ARCHIVE_PREFIXES:
        if basename.startswith(prefix):
            return True
    return False

def _aether_combined_static_lib_impl(ctx):
    cc_toolchain = find_cc_toolchain(ctx)
    out_name = ctx.attr.out if ctx.attr.out else "lib" + ctx.attr.name + ".a"
    out_file = ctx.actions.declare_file(out_name)

    static_libs = []
    seen = {}
    for target in [ctx.attr.dep] + list(ctx.attr.extra_deps):
        for li in target[CcInfo].linking_context.linker_inputs.to_list():
            for lib in li.libraries:
                archive = lib.pic_static_library or lib.static_library
                if archive and archive.path not in seen and not _is_build_time_only_archive(archive.basename):
                    seen[archive.path] = True
                    static_libs.append(archive)

    ar_tool = cc_toolchain.ar_executable
    libtool_darwin = ""
    for f in cc_toolchain.all_files.to_list():
        if f.path.endswith("/toolchain/bin/llvm-ar"):
            ar_tool = f.path
        elif f.path.endswith("/toolchain/bin/llvm-libtool-darwin"):
            libtool_darwin = f.path

    script = """set -euo pipefail
OUT="$1"
AR_TOOL="$2"
LIBTOOL_DARWIN="$3"
shift 3
if [ -z "$AR_TOOL" ] || [ ! -x "$AR_TOOL" ] || ! "$AR_TOOL" --version >/dev/null 2>&1; then
  AR_TOOL="$(command -v llvm-ar || command -v ar || echo /usr/bin/ar)"
elif [ "${AR_TOOL#/}" = "$AR_TOOL" ]; then
  AR_TOOL="$PWD/$AR_TOOL"
fi
if [ -n "$LIBTOOL_DARWIN" ] && ( [ ! -x "$LIBTOOL_DARWIN" ] || ! "$LIBTOOL_DARWIN" -V >/dev/null 2>&1 ); then
  LIBTOOL_DARWIN=""
elif [ -n "$LIBTOOL_DARWIN" ] && [ "${LIBTOOL_DARWIN#/}" = "$LIBTOOL_DARWIN" ]; then
  LIBTOOL_DARWIN="$PWD/$LIBTOOL_DARWIN"
fi
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/aether_ar.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT
LIST_FILE="$WORK_DIR/inputs.list"
: > "$LIST_FILE"
idx=0
for lib in "$@"; do
  idx=$((idx + 1))
  case "$lib" in
    *.rlib|*.a)
      sub="$WORK_DIR/$idx"
      mkdir -p "$sub"
      (
        cd "$sub"
        "$AR_TOOL" x "$OLDPWD/$lib"
        rm -f lib.rmeta lib.rmeta-link __.SYMDEF*
        for obj in *.o; do
          [ -e "$obj" ] || continue
          case "$obj" in
            *.rcgu.o)
              if [ -e "$WORK_DIR/rcgu_$obj" ]; then
                rm -f "$obj"
              else
                : > "$WORK_DIR/rcgu_$obj"
              fi
              ;;
            *)
              mv "$obj" "${idx}_${obj}"
              ;;
          esac
        done
      )
      find "$sub" -name '*.o' | sort >> "$LIST_FILE"
      ;;
  esac
done
if [ -n "$LIBTOOL_DARWIN" ]; then
  "$LIBTOOL_DARWIN" -static -o "$OUT" -filelist "$LIST_FILE"
elif command -v xcrun >/dev/null 2>&1 && xcrun -f libtool >/dev/null 2>&1; then
  xcrun libtool -static -o "$OUT" -filelist "$LIST_FILE"
else
  xargs "$AR_TOOL" rcs "$OUT" < "$LIST_FILE"
fi
"""

    args = ctx.actions.args()
    args.add(out_file.path)
    args.add(ar_tool)
    args.add(libtool_darwin)
    args.add_all(static_libs)

    ctx.actions.run_shell(
        inputs = depset(static_libs, transitive = [cc_toolchain.all_files]),
        outputs = [out_file],
        command = script,
        arguments = [args],
        mnemonic = "AetherCombinedStaticLib",
        progress_message = "Archiving self-contained static library %{output}",
    )

    return [
        DefaultInfo(files = depset([out_file])),
    ]

aether_combined_static_lib = rule(
    implementation = _aether_combined_static_lib_impl,
    attrs = {
        "dep": attr.label(
            mandatory = True,
            providers = [CcInfo],
            doc = "Rust or C++ library target whose transitive static archives should be combined.",
        ),
        "extra_deps": attr.label_list(
            default = [],
            providers = [CcInfo],
            doc = "Additional Rust or C++ library targets to combine into the archive (deduplicating shared transitive dependencies).",
        ),
        "out": attr.string(
            default = "",
            doc = "Output archive filename (e.g. libaether_client_core_shared.a).",
        ),
    },
    toolchains = use_cc_toolchain(),
    doc = "Combines a rust_library and all its transitive Rust (.rlib) and C/C++ (.a) static libraries into a single self-contained .a archive.",
)

def _runtime_mode(ctx, mode):
    """`mode`, or under "auto" the build's.

    `--define=aether_mode=development|production` decides when given (bin/aether
    passes it for the development server's builds, which share `-c opt` with the
    server binary); otherwise `-c opt` is production and anything else development.
    """
    if mode != "auto":
        return mode
    defined = ctx.var.get("aether_mode", "")
    if defined:
        if defined not in ("development", "production"):
            fail("--define=aether_mode must be development or production, not %r" % defined)
        return defined
    return "production" if ctx.var["COMPILATION_MODE"] == "opt" else "development"

def _runtime_src_dir(files):
    for f in files:
        if f.path.endswith("/src/aether.ts"):
            return f.dirname
    fail("the runtime sources must include src/aether.ts")

def build_runtime_action(ctx, config, out_dir, mode, scripts_base = "/_aether/scripts", all_lazy_chunks = False, packages = None):
    """Builds an app's web runtime into `out_dir` (a declared directory).

    Runs `aether_runtime_builder build` on `config`: the main runtime, its lazy
    chunks, the sandbox runner and `runtime.json`.

    Args:
      ctx: the rule context. Needs the private `_runtime_builder`, `_esbuild`
        and `_runtime_sources` attributes (`AETHER_RUNTIME_ATTRS`).
      config: the app's `aether_app_config.json` File.
      out_dir: the declared output directory.
      mode: the build mode, `dev` or `prod`.
      scripts_base: the URL prefix the runtime's scripts are served from.
      all_lazy_chunks: build every lazy plugin chunk, not just the planned ones.
      packages: a File with the plugins that the app's native view packages
        need (`native_view_packages.py web-plugins`), or None.
    """
    sources = ctx.files._runtime_sources
    args = ctx.actions.args()
    args.add("build")
    args.add("--config", config)
    args.add("--src", _runtime_src_dir(sources))
    args.add("--out", out_dir.path)
    args.add("--mode", mode)
    args.add("--esbuild", ctx.executable._esbuild)
    args.add("--scripts-base", scripts_base)
    args.add("--quiet")
    if all_lazy_chunks:
        args.add("--all-lazy-chunks")
    if packages:
        args.add("--packages", packages)
    ctx.actions.run(
        inputs = [config] + sources + ([packages] if packages else []),
        tools = [ctx.executable._esbuild],
        outputs = [out_dir],
        executable = ctx.executable._runtime_builder,
        arguments = [args],
        mnemonic = "AetherRuntime",
        progress_message = "Building the %s web runtime for %s" % (mode, config.short_path),
    )

AETHER_RUNTIME_ATTRS = {
    "_runtime_builder": attr.label(
        default = Label("//client/web/runtime/plan:aether_runtime_builder"),
        executable = True,
        cfg = "exec",
    ),
    "_esbuild": attr.label(
        default = Label("//deps/web:esbuild"),
        executable = True,
        cfg = "exec",
    ),
    "_runtime_sources": attr.label(
        default = Label("//client/web/runtime:runtime_sources"),
        allow_files = True,
    ),
}

def _aether_runtime_impl(ctx):
    out = ctx.actions.declare_directory(ctx.attr.out_dir_name or ctx.attr.name)
    build_runtime_action(
        ctx,
        ctx.file.config,
        out,
        _runtime_mode(ctx, ctx.attr.mode),
        scripts_base = ctx.attr.scripts_base,
        all_lazy_chunks = ctx.attr.all_lazy_chunks,
    )
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles(files = [out]))]

aether_runtime = rule(
    implementation = _aether_runtime_impl,
    attrs = dict(AETHER_RUNTIME_ATTRS, **{
        "config": attr.label(allow_single_file = True, mandatory = True, doc = "The app's aether_app_config.json."),
        "mode": attr.string(
            default = "auto",
            values = ["auto", "development", "production"],
            doc = "`auto` follows the build: `-c opt` is production, anything else development.",
        ),
        "scripts_base": attr.string(default = "/_aether/scripts", doc = "The URL the directory is served at."),
        "all_lazy_chunks": attr.bool(default = False, doc = "Build every lazy chunk, not just the plan's."),
        "out_dir_name": attr.string(default = "", doc = "Output directory name (default: the target name)."),
    }),
    doc = "Builds an app's web runtime from its aether_app_config.json into a directory: " +
          "aether.<hash>.js, plugins/<name>.<hash>.js, the sandbox runner and runtime.json.",
)

def _aether_app_dist_impl(ctx):
    out_dir_name = ctx.attr.out_dir_name if ctx.attr.out_dir_name else ctx.attr.name
    out_dir = ctx.actions.declare_directory(out_dir_name)

    # Determine src directory from entry_src or first src
    src_dir = ctx.file.entry_src.dirname if ctx.file.entry_src else ctx.files.srcs[0].dirname

    args = ctx.actions.args()
    args.add("--src", src_dir)
    args.add("--dist", out_dir.path)

    tools = [ctx.executable._native_view_stager]

    # Native view packages' web files (native_views/README.md §8).
    args.add("--native-view-stager", ctx.executable._native_view_stager.path)

    # Where the app's routes and assets live on its host, and how pages link
    # routes (aether_common::route_url). Unset keeps the app config's values.
    if ctx.attr.base_path != "<config>":
        args.add("--base-path=" + ctx.attr.base_path)
    if ctx.attr.url_style:
        args.add("--url-style", ctx.attr.url_style)

    all_inputs = (
        list(ctx.files.srcs) +
        list(ctx.files.data) +
        list(ctx.files._hermetic_fonts) +
        list(ctx.files._icon_fonts)
    )
    if ctx.file.entry_src and ctx.file.entry_src not in all_inputs:
        all_inputs.append(ctx.file.entry_src)
    if ctx.file.config and ctx.file.config not in all_inputs:
        all_inputs.append(ctx.file.config)

    # Native view packages' Bazel-built `web.vendor` files (native_views/defs.bzl
    # `web_vendor`), which the stager prefers over the manifests' candidates.
    env = {}
    vendor_map = {}
    for target in ctx.attr.native_view_vendor:
        for package, files in target[AetherNativeViewVendorInfo].packages.items():
            for staged, f in files.items():
                vendor_map.setdefault(package, {})[staged] = f.path
                all_inputs.append(f)
    if vendor_map:
        vendor_json = ctx.actions.declare_file(ctx.attr.name + "_native_view_vendor.json")
        ctx.actions.write(vendor_json, json.encode_indent(vendor_map))
        all_inputs.append(vendor_json)
        env["AETHER_NATIVE_VIEW_VENDOR"] = vendor_json.path

    # The app's own web runtime, from its config, in `mode` or under `auto` the
    # build's: `-c opt` is a production build (minified, logging stripped,
    # precompressed), any other compilation mode a development build (Aether
    # Studio integration).
    mode = _runtime_mode(ctx, ctx.attr.mode)
    if not ctx.file.config:
        fail("aether_app_dist needs `config` (the app's aether_app_config.json): its " +
             "web runtime is built from it")

    # It has the plugins that the app's native view packages need.
    package_plugins = ctx.actions.declare_file(ctx.attr.name + "_native_view_plugins.json")
    plugin_args = ctx.actions.args()
    plugin_args.add("web-plugins")
    plugin_args.add("--app", src_dir.rpartition("/")[0])
    plugin_args.add("--out", package_plugins)
    ctx.actions.run(
        inputs = list(all_inputs),
        outputs = [package_plugins],
        executable = ctx.executable._native_view_stager,
        arguments = [plugin_args],
        mnemonic = "AetherNativeViewPlugins",
        progress_message = "Listing the web runtime plugins that %s's packages need" % ctx.label,
    )
    args.add("--native-view-plugins", package_plugins)
    all_inputs.append(package_plugins)
    runtime_dir = ctx.actions.declare_directory(ctx.attr.name + "_runtime")
    build_runtime_action(ctx, ctx.file.config, runtime_dir, mode, packages = package_plugins)
    args.add("--runtime-dir", runtime_dir.path)
    all_inputs.append(runtime_dir)
    env["AETHER_MODE"] = mode

    # The bundled fonts are build outputs (//fonts), so name their directory
    # rather than leaving the bundler to look for them under the source tree.
    for f in ctx.files._icon_fonts:
        if f.basename == "MaterialIcons-Extended.ttf":
            env["AETHER_MATERIAL_ICONS_TTF"] = f.path
        elif f.basename.startswith("MaterialSymbols"):
            env["AETHER_MATERIAL_SYMBOLS_DIR"] = f.dirname
    for f in ctx.files._hermetic_fonts:
        if (f.basename == "Roboto-Regular.ttf" and f.dirname.endswith("/fonts") and
            not f.dirname.endswith("/testdata/fonts")):
            env.setdefault("AETHER_FONTS_DIR", f.dirname)

    ctx.actions.run(
        inputs = all_inputs,
        tools = tools,
        outputs = [out_dir],
        executable = ctx.executable._bundler,
        arguments = [args],
        env = env,
        mnemonic = "AetherAppBundler",
        progress_message = "Bundling Aether application into %{output}",
    )

    return [
        DefaultInfo(
            files = depset([out_dir]),
            runfiles = ctx.runfiles(files = [out_dir]),
        ),
    ]

aether_app_dist = rule(
    implementation = _aether_app_dist_impl,
    attrs = dict(AETHER_RUNTIME_ATTRS, **{
        "srcs": attr.label_list(allow_files = True, mandatory = True, doc = "Source files to bundle."),
        "data": attr.label_list(allow_files = True, default = [], doc = "Additional data files/dependencies."),
        "entry_src": attr.label(allow_single_file = True, doc = "Entry source file to determine src root."),
        "config": attr.label(allow_single_file = True, doc = "Application config json (required: the app's web runtime is built from it)."),
        "out_dir_name": attr.string(default = "", doc = "Optional output directory name."),
        "base_path": attr.string(
            default = "<config>",
            doc = "Overrides the app config's `base_path`: the path the app's routes and assets " +
                  "live under on its host (e.g. `/apps/demo` on a CDN; `\"\"` for the root). " +
                  "The default keeps the config's value.",
        ),
        "url_style": attr.string(
            default = "",
            values = ["", "clean", "html"],
            doc = "Overrides the app config's `url_style`: `html` links and shows routes as " +
                  "`<route>.html`, for a plain static host. Empty keeps the config's value.",
        ),
        "mode": attr.string(
            default = "auto",
            values = ["auto", "development", "production"],
            doc = "`auto` follows the build: `-c opt` (or `--define=aether_mode=...`) is a " +
                  "production build, anything else a development build.",
        ),
        "native_view_vendor": attr.label_list(
            providers = [AetherNativeViewVendorInfo],
            # Open-source apps take engines' web files from npm (the manifests'
            # `web.vendor` candidates) instead.
            default = [] if OPEN_SOURCE else [
                Label("//native_views:all_web_vendor"),
            ],
            doc = "Native view packages' Bazel-built `web.vendor` files (`:<name>_web_vendor` " +
                  "targets or `aether_native_view_vendor_set`s). Defaults to every first-party " +
                  "package's (`native_views:all_web_vendor`), or none in the open-source " +
                  "build; a package the app doesn't use is not staged.",
        ),
        "_native_view_stager": attr.label(
            default = Label("//tools:native_view_stager"),
            executable = True,
            cfg = "exec",
        ),
        "_bundler": attr.label(
            default = Label("//tools:aether_bundler"),
            executable = True,
            cfg = "exec",
        ),
        "_hermetic_fonts": attr.label(
            default = Label("//core:hermetic_test_fonts"),
            allow_files = True,
        ),
        "_icon_fonts": attr.label(
            default = Label("//common/material_icons:icon_fonts"),
            allow_files = True,
        ),
    }),
    doc = "Compiles and bundles an Aether application into a complete distribution directory (TreeArtifact).",
)
