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

load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")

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
                if archive and archive.path not in seen:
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

    all_inputs = list(ctx.files.srcs) + list(ctx.files.data) + list(ctx.files._hermetic_fonts)
    if ctx.file.entry_src and ctx.file.entry_src not in all_inputs:
        all_inputs.append(ctx.file.entry_src)
    if ctx.file.config and ctx.file.config not in all_inputs:
        all_inputs.append(ctx.file.config)

    env = {}
    if ctx.file.three_live_bundle:
        env["THREE_LIVE_WEB_BUNDLE"] = ctx.file.three_live_bundle.path
        all_inputs.append(ctx.file.three_live_bundle)
    if ctx.file.xr_live_bundle:
        env["XR_LIVE_WEB_BUNDLE"] = ctx.file.xr_live_bundle.path
        all_inputs.append(ctx.file.xr_live_bundle)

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
    attrs = {
        "srcs": attr.label_list(allow_files = True, mandatory = True, doc = "Source files to bundle."),
        "data": attr.label_list(allow_files = True, default = [], doc = "Additional data files/dependencies."),
        "entry_src": attr.label(allow_single_file = True, doc = "Entry source file to determine src root."),
        "config": attr.label(allow_single_file = True, doc = "Application config json."),
        "out_dir_name": attr.string(default = "", doc = "Optional output directory name."),
        "three_live_bundle": attr.label(
            allow_single_file = True,
            doc = "Optional ThreeLive web bundle target (e.g. //three_live/three-live:compile_three_live_full_min), " +
                  "the `${THREE_LIVE_WEB_BUNDLE}` vendor source of `@aether/three-live`.",
        ),
        "xr_live_bundle": attr.label(
            allow_single_file = True,
            doc = "Optional XRLive web bundle target (e.g. //three_live/xr-live:compile_xr_live_full_min), " +
                  "the `${XR_LIVE_WEB_BUNDLE}` vendor source of `@aether/three-live`.",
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
    },
    doc = "Compiles and bundles an Aether application into a complete distribution directory (TreeArtifact).",
)
