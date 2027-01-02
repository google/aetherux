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

"""Pinned downloads the //deps packages expose, and the Three-Live engine."""

load("@bazel_tools//tools/build_defs/repo:http.bzl", "http_archive", "http_file")

# Fonts the renderer and its tests load: repository -> (URL, SHA-256). Noto
# comes from google/fonts and Material Symbols from material-design-icons, both
# at pinned commits, and Noto Color Emoji (bitmap) from noto-emoji v2.038.
# Roboto, Material Icons Extended, and Noto Emoji ship in the repository
# (deps/fonts/vendored/) because their exact versions aren't published.
FONTS = {
    "aether_font_notoserif": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notoserif/NotoSerif%5Bwdth%2Cwght%5D.ttf",
        "4d8e6761424656867019081a1a01336f3cb086982682698714054fc33f782713",
    ),
    "aether_font_notosanstc": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notosanstc/NotoSansTC%5Bwght%5D.ttf",
        "864727d210d54f2537bbe23b3a839436c3992af72de9322af5270897246bd44f",
    ),
    "aether_font_notosanssymbols": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notosanssymbols/NotoSansSymbols%5Bwght%5D.ttf",
        "f7e7e04b4a24b6c78893d50cbfd2b2f6cae49617ab047bfef668d252adb128f7",
    ),
    "aether_font_notosanssymbols2_regular": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notosanssymbols2/NotoSansSymbols2-Regular.ttf",
        "7d5fb73b7ca67a6798101741f5d280a3d016a56a197afcd4199dbb57b4b82a21",
    ),
    "aether_font_notosanssc": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf",
        "a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da",
    ),
    "aether_font_notosansmono": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notosansmono/NotoSansMono%5Bwdth%2Cwght%5D.ttf",
        "2cb2adb378a8f574213e23df697050b83c54c27df465a2015552740b2769a081",
    ),
    "aether_font_notosansmath_regular": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notosansmath/NotoSansMath-Regular.ttf",
        "3f495fe933c06786e4d5f6d86b8ee70b6753a68ee3b9d87528726de0f6e2c47d",
    ),
    "aether_font_notosanskr": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notosanskr/NotoSansKR%5Bwght%5D.ttf",
        "194018e6b2b293a7964f037b25c0249ce1418bc9ab3c971060a03aa57861e252",
    ),
    "aether_font_notosansjp": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notosansjp/NotoSansJP%5Bwght%5D.ttf",
        "c2f3b4d463500a2ddcd3849cded1fceeb9fd6d1c32e6cbecd568453ba50fc68f",
    ),
    "aether_font_notosanshebrew": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notosanshebrew/NotoSansHebrew%5Bwdth%2Cwght%5D.ttf",
        "7ef36a2c3593758cdb622e1bdef4f84523e92fbc3ccc667438dd80ff54c2de88",
    ),
    "aether_font_notonaskharabic": (
        "https://raw.githubusercontent.com/google/fonts/ea38d571f5afd617cab890d5e86377c75ced3e99/ofl/notonaskharabic/NotoNaskhArabic%5Bwght%5D.ttf",
        "67b5a525a661b607971fbd3f96a81b89d3a768e74534fca84f18ac97e6fab72f",
    ),
    "aether_font_materialsymbolsoutlined": (
        "https://raw.githubusercontent.com/google/material-design-icons/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/variablefont/MaterialSymbolsOutlined%5BFILL%2CGRAD%2Copsz%2Cwght%5D.ttf",
        "f7837ba8573d9a7a74931618ced8307bc81f96d49af296bf6c8052c772ed5282",
    ),
    "aether_font_materialsymbolsrounded": (
        "https://raw.githubusercontent.com/google/material-design-icons/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/variablefont/MaterialSymbolsRounded%5BFILL%2CGRAD%2Copsz%2Cwght%5D.ttf",
        "7e74e36533ccee12c2b81e75bfcf3ccf123d3bb7e7e46d65d94445f23db0c97c",
    ),
    "aether_font_materialsymbolssharp": (
        "https://raw.githubusercontent.com/google/material-design-icons/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/variablefont/MaterialSymbolsSharp%5BFILL%2CGRAD%2Copsz%2Cwght%5D.ttf",
        "1fd72f99ec1f44ec461c74f99341c1dcfa8c140d7087a2902e747d4ee01e379b",
    ),
    "aether_font_notocoloremoji": (
        "https://raw.githubusercontent.com/googlefonts/noto-emoji/v2.038/fonts/NotoColorEmoji.ttf",
        "5a953e4c2c3c650c37d9e996eae6fef08414854871e1f9a916daf4c59527f008",
    ),
}

ESBUILD_VERSION = "0.28.2"

# esbuild's prebuilt binaries from npm: platform -> SHA-256.
ESBUILD = {
    "linux-x64": "9573bb2233aab0f9ea7647d5cca9726113cc1768de61d66b17267f4db84488f6",
    "linux-arm64": "a96dbfa41d3ef5dbd1ef22b1c10d5187be9267e86093a870f06402a7ec931596",
    "darwin-arm64": "1980cde09749094452b20d36ff267585ccb3f72749c7bc97291cd9996ccf5a2a",
    "darwin-x64": "abb6a7a895aaf2cc0df36fecc3bf0042479ffec51a643a056d54e9109f27db55",
}

# The Three-Live engine (github.com/google/three-live), as published to npm:
# package -> (version, SHA-256).
THREE_LIVE_NPM = {
    "three-live": ("2.3.1", "0feec87745e916835d698f411d79ee7913ad863f44a2648ff4c48fcb7d8eecc9"),
}

# The engine's Rust compiler and Boa-free kernels, as published to crates.io:
# (version, SHA-256 of the `.crate`).
THREE_LIVE_CRATE = ("2.3.1", "80bba50592a4247b04ce62b5e8ef22eea4a972a2e137d71cbc7219269efba966")

# The engine's Android libraries, as published to JitPack: library ->
# (version, SHA-256 of the AAR).
THREE_LIVE_AARS = {
    "kernels": ("v2.3.1", "4074e930f090c1733b14bd2818ab27f6b5d1cc1f898940672b3c12dcaa520e34"),
    "runtime": ("v2.3.1", "a23bc3b28f7fec97bb0f39bbbd9c803843ed3d53ec87504c2e7b22cee39e73d0"),
}

# The engine's iOS Swift/C sources, from its pinned GitHub release archive:
# (version, SHA-256 of the `.tar.gz`).
THREE_LIVE_IOS = ("2.3.1", "5a5ba994352d448682791e725649330395315b62235300b278f957ad0f26b18d")

# Targets native_views/three-live/engine.bzl names in the engine: package ->
# {target: file in that npm package's dist/}. The web bundles come from npm;
# targets built from the crate, AARs, and iOS sources above are in
# _THREE_LIVE_BUILDS.
THREE_LIVE_TARGETS = {
    "compiler": {},
    "mobile": {},
    "three-live": {
        "compile_three_author_engine": "three-author-engine.js",
        "compile_three_live_full_min": "three-live-full.min.js",
        "compile_three_live_full_webgpu_min": "three-live-full-webgpu.min.js",
        "compile_three_live_ai_min": "three-live-ai.min.js",
        "compile_three_live_edits_min": "three-live-edits.min.js",
        "compile_three_live_kit_architecture_min": "three-live-kit-architecture.min.js",
        "compile_three_live_kit_furniture_min": "three-live-kit-furniture.min.js",
        "compile_three_live_kit_industrial_min": "three-live-kit-industrial.min.js",
        "compile_three_live_kit_interior_min": "three-live-kit-interior.min.js",
        "compile_three_live_kit_landscape_min": "three-live-kit-landscape.min.js",
        "compile_three_live_kit_mechanical_min": "three-live-kit-mechanical.min.js",
        "compile_three_live_kit_science_min": "three-live-kit-science.min.js",
        "compile_three_live_kits_min": "three-live-kits.min.js",
        "compile_three_live_layers_min": "three-live-layers.min.js",
        "compile_three_live_lighting_min": "three-live-lighting.min.js",
        "compile_three_live_meshopt_min": "three-live-meshopt.min.js",
        "compile_three_live_mirrors_min": "three-live-mirrors.min.js",
        "compile_three_live_procedural_min": "three-live-procedural.min.js",
        "compile_three_live_robotics_min": "three-live-robotics.min.js",
        "compile_three_live_sim_min": "three-live-sim.min.js",
        "compile_three_live_spatial_min": "three-live-spatial.min.js",
        "compile_three_live_splat_webgpu_min": "three-live-splat-webgpu.min.js",
        "compile_three_live_walkthrough_min": "three-live-walkthrough.min.js",
        "compile_three_live_xr_min": "three-live-xr.min.js",
        "compile_three_live_xr_sensors_min": "three-live-xr-sensors.min.js",
        "engine-requirements.json": "engine-requirements.json",
    },
}

# The engine's own Bazel rules for these targets, with its dependencies taken
# from //deps.
_KERNELS_SRCS = """[
        "src/ao_bake.rs",
        "src/constants.rs",
        "src/geometry.rs",
        "src/jni.rs",
        "src/kernels.rs",
        "src/lib.rs",
        "src/material_preset.rs",
        "src/meshopt.rs",
        "src/planar_mirror.rs",
        "src/resource_cache.rs",
        "src/section_cap.rs",
        "src/usdz.rs",
    ] + glob([
        "src/native_*.rs",
        "src/sim_core/**/*.rs",
    ])"""

_THREE_LIVE_BUILDS = {
    "compiler": """
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_shared_library")

# The Boa-backed compiler.
rust_library(
    name = "three_live_compiler",
    srcs = glob(["src/**/*.rs"], exclude = ["src/main.rs"]),
    crate_features = [
        "boa",
        "jni",
        "kernels",
    ],
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = [
        "//three-live:three_author_engine_asset",
        "@//deps/rust:boa_engine",
        "@//deps/rust:jni_v0_21",
        "@//deps/rust:jpeg-decoder",
        "@//deps/rust:miniz_oxide",
        "@//deps/rust:serde",
        "@//deps/rust:serde_json",
    ],
)

# Stateless, Boa-free native geometry, texture, PNG, CRC-32, and USDZ
# accelerators.
rust_library(
    name = "three_live_kernels",
    srcs = KERNELS_SRCS,
    crate_features = [
        "jni",
        "kernels",
    ],
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = [
        "@//deps/rust:jni_v0_21",
        "@//deps/rust:miniz_oxide",
    ],
)

rust_shared_library(
    name = "three_live_kernels_shared",
    srcs = KERNELS_SRCS,
    crate_features = [
        "jni",
        "kernels",
    ],
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = [
        "-Copt-level=3",
        "-Ccodegen-units=1",
        "-Cstrip=symbols",
        "-Cpanic=unwind",
    ],
    deps = [
        "@//deps/rust:jni_v0_21",
        "@//deps/rust:miniz_oxide",
    ],
)
""".replace("KERNELS_SRCS", _KERNELS_SRCS),
    "mobile": """
load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
load("@rules_android//rules:rules.bzl", "aar_import")
load("@rules_cc//cc:objc_library.bzl", "objc_library")
load("@rules_swift//swift:swift_library.bzl", "swift_library")

_APPLE_ONLY = [] if "@platforms//os:osx" in HOST_CONSTRAINTS else ["@platforms//:incompatible"]

aar_import(
    name = "threelive_android_kernels",
    aar = "kernels.aar",
)

aar_import(
    name = "threelive_android_runtime",
    aar = "runtime.aar",
    deps = ["@//deps/java:kotlinx_coroutines"],
)

swift_library(
    name = "ThreeLiveRuntime",
    srcs = glob(["ios/Sources/ThreeLiveRuntime/**/*.swift"]),
    module_name = "three_live_mobile_ThreeLiveRuntime",
    target_compatible_with = _APPLE_ONLY,
    deps = [
        "@//deps/apple:ARKit",
        "@//deps/apple:AVFoundation",
        "@//deps/apple:Combine",
        "@//deps/apple:Compression",
        "@//deps/apple:CoreGraphics",
        "@//deps/apple:CoreImage",
        "@//deps/apple:Dispatch",
        "@//deps/apple:Foundation",
        "@//deps/apple:Metal",
        "@//deps/apple:QuickLook",
        "@//deps/apple:RealityKit",
        "@//deps/apple:RoomPlan",
        "@//deps/apple:Speech",
        "@//deps/apple:UIKit",
        "@//deps/apple:Vision",
        "@//deps/apple:simd",
    ],
)

objc_library(
    name = "ThreeLiveKernelsC",
    hdrs = ["ios/Sources/ThreeLiveKernelsC/include/ThreeLiveKernels.h"],
    includes = ["ios/Sources/ThreeLiveKernelsC/include"],
    module_name = "three_live_mobile_ThreeLiveKernelsC",
    target_compatible_with = _APPLE_ONLY,
    deps = ["//compiler:three_live_kernels"],
)

swift_library(
    name = "ThreeLiveKernels",
    srcs = glob(["ios/Sources/ThreeLiveKernels/**/*.swift"]),
    copts = [
        "-module-alias",
        "ThreeLiveKernelsC=three_live_mobile_ThreeLiveKernelsC",
    ],
    module_name = "three_live_mobile_ThreeLiveKernels",
    target_compatible_with = _APPLE_ONLY,
    deps = [
        ":ThreeLiveKernelsC",
        "@//deps/apple:Foundation",
    ],
)

# The simulation's Swift API, for compiling against. Its library is in the
# release's xcframework, which apps get through SwiftPM.
objc_library(
    name = "ThreeLiveSimulationC",
    hdrs = ["simulation/core/three_live_sim.h"],
    includes = ["simulation/core"],
    module_name = "three_live_mobile_ThreeLiveSimulationC",
    target_compatible_with = _APPLE_ONLY,
)

swift_library(
    name = "ThreeLiveSimulation",
    srcs = ["simulation/ios/ThreeLiveSimulation.swift"],
    copts = [
        "-module-alias",
        "ThreeLiveSimulationC=three_live_mobile_ThreeLiveSimulationC",
    ],
    module_name = "three_live_mobile_ThreeLiveSimulation",
    target_compatible_with = _APPLE_ONLY,
    deps = [":ThreeLiveSimulationC"],
)
""",
    "three-live": """
# The compiler's embedded engine (`EMBEDDED_THREE_AUTHOR_ENGINE_JS`).
genrule(
    name = "generate_three_author_engine_rs",
    srcs = [":compile_three_author_engine"],
    outs = ["three_author_engine_asset.rs"],
    cmd = \"\"\"
echo "// Generated embedded three-author asset" > $@
echo "pub const EMBEDDED_THREE_AUTHOR_ENGINE_JS: &str = r####\\\\"" >> $@
cat $(execpath :compile_three_author_engine) >> $@
echo "\\\\"####;" >> $@
\"\"\",
)

load("@rules_rust//rust:defs.bzl", "rust_library")

rust_library(
    name = "three_author_engine_asset",
    srcs = [":generate_three_author_engine_rs"],
    edition = "2021",
)
""",
}

def _three_live_impl(repository_ctx):
    for npm_package, (version, sha256) in THREE_LIVE_NPM.items():
        repository_ctx.download_and_extract(
            url = "https://registry.npmjs.org/{p}/-/{p}-{v}.tgz".format(p = npm_package, v = version),
            sha256 = sha256,
            stripPrefix = "package",
            output = "npm/" + npm_package,
        )
    crate_version, crate_sha256 = THREE_LIVE_CRATE
    repository_ctx.download_and_extract(
        url = "https://static.crates.io/crates/three-live-compiler/three-live-compiler-{v}.crate".format(v = crate_version),
        sha256 = crate_sha256,
        type = "tar.gz",
        stripPrefix = "three-live-compiler-" + crate_version,
        output = "compiler",
    )
    for library, (version, sha256) in THREE_LIVE_AARS.items():
        repository_ctx.download(
            url = "https://jitpack.io/com/github/google/three-live/{l}/{v}/{l}-{v}.aar".format(l = library, v = version),
            sha256 = sha256,
            output = "mobile/{l}.aar".format(l = library),
        )
    ios_version, ios_sha256 = THREE_LIVE_IOS
    for source, output in {
        "mobile/ios": "mobile/ios",
        "simulation/core/include": "mobile/simulation/core",
        "simulation/ios/Sources/ThreeLiveSimulation": "mobile/simulation/ios",
    }.items():
        repository_ctx.download_and_extract(
            url = "https://github.com/google/three-live/archive/refs/tags/v{v}.tar.gz".format(v = ios_version),
            sha256 = ios_sha256,
            stripPrefix = "three-live-{v}/{s}".format(v = ios_version, s = source),
            output = output,
        )
    repository_ctx.file("MODULE.bazel", 'module(name = "three_live")\n')
    repository_ctx.file("BUILD.bazel", "")
    for package, targets in THREE_LIVE_TARGETS.items():
        build = _THREE_LIVE_BUILDS.get(package, "").split("\n")
        rules = [line + "\n" for line in build if line.startswith("load(")]
        rules.append('package(default_visibility = ["//visibility:public"])\n')
        for target, dist_file in targets.items():
            repository_ctx.symlink("npm/three-live/dist/" + dist_file, package + "/" + dist_file)
            if target == dist_file:
                rules.append('exports_files(["%s"])\n' % dist_file)
            else:
                rules.append('filegroup(name = "%s", srcs = ["%s"])\n' % (target, dist_file))
        rules.append("\n".join([line for line in build if not line.startswith("load(")]))
        repository_ctx.file(package + "/BUILD.bazel", "".join(rules))

# The Three-Live engine: its web bundles from npm, its compiler and kernels
# from crates.io, its Android libraries from JitPack, and its Boa-free iOS
# Swift/C libraries from its pinned GitHub release archive.
_three_live = repository_rule(implementation = _three_live_impl)

def _downloads_impl(module_ctx):
    _three_live(name = "three_live")
    for name, (url, sha256) in FONTS.items():
        http_file(
            name = name,
            urls = [url],
            sha256 = sha256,
            downloaded_file_path = "font.ttf",
        )
    for platform, sha256 in ESBUILD.items():
        http_archive(
            name = "aether_esbuild_" + platform.replace("-", "_"),
            urls = ["https://registry.npmjs.org/@esbuild/{p}/-/{p}-{v}.tgz".format(
                p = platform,
                v = ESBUILD_VERSION,
            )],
            sha256 = sha256,
            strip_prefix = "package",
            build_file_content = 'exports_files(["bin/esbuild"])\n',
        )
    http_archive(
        name = "aether_codemirror",
        urls = ["https://registry.npmjs.org/codemirror/-/codemirror-5.65.6.tgz"],
        sha256 = "1e628f90205ffb43c85cab77bac93d52f44e936fb3ac2f4dbd0d68b9c0c835e0",
        strip_prefix = "package",
        build_file_content = 'exports_files(glob(["**"]))\n',
    )
    http_archive(
        name = "aether_lottie_ios",
        urls = ["https://github.com/airbnb/lottie-ios/archive/refs/tags/4.5.0.tar.gz"],
        sha256 = "19331301191304d77d070016598c6b365e4e61060d4cf80bcfc48da6cf11bb9a",
        strip_prefix = "lottie-ios-4.5.0",
        build_file_content = """
load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
load("@rules_swift//swift:swift_library.bzl", "swift_library")

swift_library(
    name = "Lottie",
    srcs = glob(["Sources/**/*.swift"]),
    module_name = "Lottie",
    target_compatible_with = [] if "@platforms//os:osx" in HOST_CONSTRAINTS else ["@platforms//:incompatible"],
    visibility = ["//visibility:public"],
)
""",
    )
    return module_ctx.extension_metadata(reproducible = True)

downloads = module_extension(implementation = _downloads_impl)
