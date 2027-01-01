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

# Android-specific compile targets for the core engine JNI wrapper
load("//build_defs:android.bzl", "android_library", "android_local_test")
load("//build_defs:cc.bzl", "cc_library")
load("//build_defs:core_library.bzl", "rust_core_shared_library")
load("//build_defs:rust.bzl", "rust_shared_library", "rust_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# Read by //tools:run_web_runtime_test,
# which checks that no target here sets `-Cpanic=abort`.
exports_files([
    "AndroidManifest.xml",
    "BUILD",
])

cc_library(
    name = "android_log_lib",
    additional_linker_inputs = select({
        "//build_defs:android": ["//deps/platform:jni.lds"],
        "//conditions:default": [],
    }),
    linkopts = select({
        "//build_defs:android": [
            "-llog",
            "-Wl,--version-script=$(execpath //deps/platform:jni.lds)",
            "-Wl,--gc-sections",
            "-Wl,--icf=all",
            "-Wl,--exclude-libs,ALL",
            "-Wl,--no-eh-frame-hdr",
            "-Wl,--strip-all",
        ],
        "//conditions:default": [],
    }),
)

# `--define=tracing=enabled` compiles the `JNI_OnLoad` systrace sections into the
# shared libraries (crate feature `atrace`, Android only).
config_setting(
    name = "tracing_enabled",
    define_values = {"tracing": "enabled"},
)

# `libandroid.so` for the `ATrace_*` calls compiled in under `:tracing_enabled`.
cc_library(
    name = "android_atrace_lib",
    linkopts = select({
        "//build_defs:android": ["-landroid"],
        "//conditions:default": [],
    }),
)

_ANDROID_CORE_SRCS = [
    "//core:core_common_srcs",
    "//core:core_jni_srcs",
]

_ANDROID_CORE_COMPILE_DATA = [
    "//core:src/jni_node_accessors.rs",
    "//core:src/node_shallow_copy.rs",
]

_ANDROID_CORE_RUSTC_ENV = {
    "JNI_NODE_ACCESSORS_RS": "$(execpath //core:src/jni_node_accessors.rs)",
    "NODE_SHALLOW_COPY_RS": "$(execpath //core:src/node_shallow_copy.rs)",
}

_ANDROID_CORE_RUSTC_FLAGS = [
    "-Copt-level=3",
    "-Ccodegen-units=1",
    "-Clink-arg=-Wl,-z,max-page-size=16384",
    "-Cstrip=symbols",
    "--cfg=jni",
] + select({
    "//build_defs:android": [
        "-Cpanic=abort",
        "-Cforce-unwind-tables=no",
    ],
    "//conditions:default": ["-Cpanic=unwind"],
})

_ANDROID_CORE_DEPS = [
    ":android_log_lib",
    "//common:aether_common",
    "//core:aether_build_version",
    "//core/layout_solver:aether_layout_solver",
    "//core/lazy_scroll:aether_lazy_scroll",
    "//core/render_flags:aether_render_flags",
    "//protocol:aether_literal_json",
    "//protocol:expr_rust_proto",
    "//protocol:layout_rust_proto",
    "//protocol:protobuf",
    "//protocol:repository_bundle_rust_proto",
    "//protocol/style_kv:aether_style_kv",
    "//deps/rust:arc-swap",
    "//deps/rust:crossbeam-queue",
    "//deps/rust:jni_v0_21",
    "//deps/rust:lazy_static",
    "//deps/rust:libc",
    "//deps/rust:log",
    "//deps/rust:regex-lite",
    "//deps/rust:rustybuzz",
    "//deps/rust:serde",
    "//deps/rust:serde_json",
    "//deps/rust:unicode-bidi",
    "//deps/rust:unicode-properties",
    "//deps/rust:unicode-segmentation",
] + select({
    ":tracing_enabled": [":android_atrace_lib"],
    "//conditions:default": [],
})

# JNI Shared library compiling native JNI wrappers
rust_core_shared_library(
    name = "aether_client_core_shared",
    srcs = _ANDROID_CORE_SRCS,
    compile_data = _ANDROID_CORE_COMPILE_DATA,
    crate_features = [
        "boa_scripting",
        "jit_resolver",
        "log_diag",
    ] + select({
        ":tracing_enabled": ["atrace"],
        "//conditions:default": [],
    }),
    crate_root = "//core:src/lib.rs",
    edition = "2021",
    malloc = "//deps/platform:system_malloc",
    rustc_env = _ANDROID_CORE_RUSTC_ENV,
    rustc_flags = _ANDROID_CORE_RUSTC_FLAGS,
    deps = _ANDROID_CORE_DEPS + [
        "//deps/rust:boa_engine",
    ],
)

# Lean Android JNI Shared library (zero-scripting build)
rust_shared_library(
    name = "aether_client_core_shared_lean",
    srcs = _ANDROID_CORE_SRCS,
    compile_data = _ANDROID_CORE_COMPILE_DATA,
    crate_features = [
        "jit_resolver",
        "log_diag",
    ] + select({
        ":tracing_enabled": ["atrace"],
        "//conditions:default": [],
    }),
    crate_root = "//core:src/lib.rs",
    edition = "2021",
    malloc = "//deps/platform:system_malloc",
    rustc_env = _ANDROID_CORE_RUSTC_ENV,
    rustc_flags = _ANDROID_CORE_RUSTC_FLAGS,
    deps = _ANDROID_CORE_DEPS,
)

# Modern android_library compiling Kotlin JNI test sources natively!
android_library(
    name = "aether_client_core_kt_test_lib",
    testonly = True,
    srcs = ["test/StateStoreTest.kt"],
    manifest = "AndroidManifest.xml",
    deps = [
        "//client/android/compose:aether_client_android_sdk",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

# Re-aliase our dynamic Rust binary target under a standard C++ library wrapper
# This forces Bazel to extract and mount 'libaether_client_core_shared.so' directly inside JVM _solib root paths!
cc_library(
    name = "aether_client_core_shared_cc",
    srcs = [":aether_client_core_shared"],
    alwayslink = 1,
)

# Lean (no-Boa) C++ library wrapper for Android targets that only use pre-compiled Expr ASTs.
cc_library(
    name = "aether_client_core_shared_lean_cc",
    srcs = [":aether_client_core_shared_lean"],
    alwayslink = 1,
)

# Robolectric local runner executing compiled Kotlin JNI tests in the JVM sandbox natively
android_local_test(
    name = "aether_client_core_android_test",
    data = [
        ":aether_client_core_shared",
    ],
    jvm_flags = [
        "-Djava.library.path=" + package_name(),
    ],
    manifest = "AndroidManifest.xml",
    test_class = "com.google.aetherux.render.StateStoreTest",
    deps = [
        ":aether_client_core_kt_test_lib",
        ":aether_client_core_shared_cc",  # Direct dynamic C++ wrapper linkage!
    ],
)

android_library(
    name = "upb_node_bridge_registration_test_lib",
    testonly = True,
    srcs = ["test/UpbNodeBridgeRegistrationTest.kt"],
    manifest = "AndroidManifest.xml",
    deps = [
        "//client/android/compose:aether_client_android_sdk",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

# Every generated node accessor is bound exactly once across the split
# `UpbNodeBridgeN` classes (`register_node_accessors` in `jni_bridge.rs`).
android_local_test(
    name = "upb_node_bridge_registration_test",
    data = [
        ":aether_client_core_shared",
    ],
    jvm_flags = [
        "-Djava.library.path=" + package_name(),
    ],
    manifest = "AndroidManifest.xml",
    test_class = "com.google.aetherux.render.UpbNodeBridgeRegistrationTest",
    deps = [
        ":aether_client_core_shared_cc",
        ":upb_node_bridge_registration_test_lib",
    ],
)

android_library(
    name = "script_modules_test_lib",
    testonly = True,
    srcs = ["test/ScriptModulesTest.kt"],
    manifest = "AndroidManifest.xml",
    deps = [
        "//client/android/compose:aether_client_android_sdk",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

# `ScriptModules` over the real JNI core (`jni_script_modules.rs`).
android_local_test(
    name = "script_modules_test",
    data = [
        ":aether_client_core_shared",
    ],
    jvm_flags = [
        "-Djava.library.path=" + package_name(),
    ],
    manifest = "AndroidManifest.xml",
    test_class = "com.google.aetherux.render.ScriptModulesTest",
    deps = [
        ":aether_client_core_shared_cc",
        ":script_modules_test_lib",
    ],
)

# Unit tests of the JNI crate (`--cfg=jni`): `jni_node_tree.rs` and `jni_bridge.rs` are not
# compiled into `aether-client-core_test`. Runs `flat_scene_thread_tests` (prefetch thread vs
# edits and a concurrent viewport close) on the host. `crate = ":aether_client_core_shared"` is
# not possible (a `rust_shared_library` provides no CrateInfo), so the sources are listed.
rust_test(
    name = "aether_client_core_jni_test",
    srcs = _ANDROID_CORE_SRCS + [
        "//core:core_common_test_srcs",
    ],
    compile_data = [
        "//conformance:testdata/auth_account_reset_corpus.json",
        "//conformance:testdata/playback_corpus.json",
        "//conformance:testdata/media_session_corpus.json",
        "//conformance:testdata/notifications_tap_routing_corpus.json",
        "//conformance:testdata/state_semantics_corpus.json",
        "//conformance:testdata/agent_tools_corpus.json",
        "//conformance:testdata/canvas_budget_corpus.json",
        "//conformance:testdata/transition_vectors.json",
        "//core:src/jni_node_accessors.rs",
        "//core:src/node_shallow_copy.rs",
        "//core:src/shared_bundle.js",
        "//core:test/search_dashboard.pb",
    ],
    crate_features = [
        "boa_scripting",
        "jit_resolver",
        "log_diag",
    ],
    crate_root = "//core:src/lib.rs",
    data = [
        "//compilers/jsx:conformance",
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/lazy_scroll_plans.json",
        "//apps/aetherux/src/styles:global.css",
        "//core:hermetic_test_fonts",
        "//core:src/shared_bundle.js",
        "//core:test/search_dashboard.pb",
        "//tools:testing/testdata/expression_test_cases.json",
    ],
    edition = "2021",
    # Tests share the core's process-wide state (the token resolver and style
    # table, the entity arena, the script worker), which most of them write, so
    # they run one at a time.
    env = {"RUST_TEST_THREADS": "1"},
    rustc_env = {
        "AGENT_TOOLS_CORPUS_JSON": "$(execpath //conformance:testdata/agent_tools_corpus.json)",
        "AUTH_ACCOUNT_RESET_CORPUS_JSON": "$(execpath //conformance:testdata/auth_account_reset_corpus.json)",
        "JNI_NODE_ACCESSORS_RS": "$(execpath //core:src/jni_node_accessors.rs)",
        "NODE_SHALLOW_COPY_RS": "$(execpath //core:src/node_shallow_copy.rs)",
        "MEDIA_SESSION_CORPUS_JSON": "$(execpath //conformance:testdata/media_session_corpus.json)",
        "NOTIFICATIONS_TAP_ROUTING_CORPUS_JSON": "$(execpath //conformance:testdata/notifications_tap_routing_corpus.json)",
        "PLAYBACK_CORPUS_JSON": "$(execpath //conformance:testdata/playback_corpus.json)",
        "STATE_SEMANTICS_CORPUS_JSON": "$(execpath //conformance:testdata/state_semantics_corpus.json)",
        "TRANSITION_VECTORS_JSON": "$(execpath //conformance:testdata/transition_vectors.json)",
        "CANVAS_BUDGET_CORPUS_JSON": "$(execpath //conformance:testdata/canvas_budget_corpus.json)",
    },
    rustc_flags = [
        "--cfg=jni",
        "-Cpanic=unwind",
    ],
    deps = [
        ":android_log_lib",
        "//client/web/ssr:aether_web_ssr",
        "//common:aether_common",
        "//compilers/jsx:aether_compiler",
        "//compilers/styles:aether_styles",
        "//core:aether_build_version",
        "//core/layout_solver:aether_layout_solver",
        "//core/lazy_scroll:aether_lazy_scroll",
        "//core/render_flags:aether_render_flags",
        "//deps/rust:arc-swap",
        "//deps/rust:boa_engine",
        "//deps/rust:crossbeam-queue",
        "//deps/rust:jni_v0_21",
        "//deps/rust:lazy_static",
        "//deps/rust:libc",
        "//deps/rust:log",
        "//deps/rust:regex-lite",
        "//deps/rust:rustybuzz",
        "//deps/rust:serde",
        "//deps/rust:serde_json",
        "//deps/rust:tempfile",
        "//deps/rust:unicode-bidi",
        "//deps/rust:unicode-properties",
        "//deps/rust:unicode-segmentation",
        "//protocol:aether_literal_json",
        "//protocol:expr_rust_proto",
        "//protocol:layout_rust_proto",
        "//protocol:protobuf",
        "//protocol:repository_bundle_rust_proto",
        "//protocol/style_kv:aether_style_kv",
    ],
)

rust_test(
    name = "aether-client-core_test",
    compile_data = [
        "//conformance:testdata/auth_account_reset_corpus.json",
        "//conformance:testdata/playback_corpus.json",
        "//conformance:testdata/media_session_corpus.json",
        "//conformance:testdata/notifications_tap_routing_corpus.json",
        "//conformance:testdata/state_semantics_corpus.json",
        "//conformance:testdata/agent_tools_corpus.json",
        "//conformance:testdata/canvas_budget_corpus.json",
        "//conformance:testdata/transition_vectors.json",
        "//core:src/c_node_accessors.rs",
        # Read as text by `jni_bridge_declares_no_panic_sites`, as in
        # `core:aether_core_test`.
        "//core:src/jni_bridge.rs",
        "//core:src/jni_onload.rs",
        "//core:src/jni_state_and_callbacks.rs",
        "//core:src/jni_viewport_and_cache.rs",
        "//core:src/node_shallow_copy.rs",
        "//core:src/shared_bundle.js",
        "//core:test/search_dashboard.pb",
    ],
    crate = "//client/core/ios:aether_client_core_shared",
    crate_features = [
        "boa_scripting",
        "jit_resolver",
        "uniffi_bindings",
    ],
    data = [
        "//compilers/jsx:conformance",
        # FastText shapes with real faces, as in `core:aether_core_test`.
        "//core:hermetic_test_fonts",
        "//core:src/shared_bundle.js",
        "//tools:testing/testdata/expression_test_cases.json",
        # `lazy_scroll_host.rs`, `mod golden`.
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/lazy_scroll_plans.json",
        "//apps/aetherux/src/styles:global.css",
        "//core:test/search_dashboard.pb",
    ],
    # Tests share the core's process-wide state (the token resolver and style
    # table, the entity arena, the script worker), which most of them write, so
    # they run one at a time.
    env = {"RUST_TEST_THREADS": "1"},
    rustc_env = {
        "AGENT_TOOLS_CORPUS_JSON": "$(execpath //conformance:testdata/agent_tools_corpus.json)",
        "AUTH_ACCOUNT_RESET_CORPUS_JSON": "$(execpath //conformance:testdata/auth_account_reset_corpus.json)",
        "C_NODE_ACCESSORS_RS": "$(execpath //core:src/c_node_accessors.rs)",
        "NODE_SHALLOW_COPY_RS": "$(execpath //core:src/node_shallow_copy.rs)",
        "MEDIA_SESSION_CORPUS_JSON": "$(execpath //conformance:testdata/media_session_corpus.json)",
        "NOTIFICATIONS_TAP_ROUTING_CORPUS_JSON": "$(execpath //conformance:testdata/notifications_tap_routing_corpus.json)",
        "PLAYBACK_CORPUS_JSON": "$(execpath //conformance:testdata/playback_corpus.json)",
        "STATE_SEMANTICS_CORPUS_JSON": "$(execpath //conformance:testdata/state_semantics_corpus.json)",
        "TRANSITION_VECTORS_JSON": "$(execpath //conformance:testdata/transition_vectors.json)",
        "CANVAS_BUDGET_CORPUS_JSON": "$(execpath //conformance:testdata/canvas_budget_corpus.json)",
    },
    rustc_flags = [
        "-Cpanic=unwind",
    ],
    deps = [
        "//client/web/ssr:aether_web_ssr",
        "//common:aether_common",
        "//compilers/jsx:aether_compiler",
        "//compilers/styles:aether_styles",
        "//deps/rust:serde",
        "//deps/rust:tempfile",
    ],
)

filegroup(
    name = "testdata",
    srcs = ["//core:test/search_dashboard.pb"],
)
