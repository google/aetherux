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

# Corrected Android SDK compilation rule linking the android-constrained core engine!

load("//build_defs:android.bzl", "android_binary", "android_instrumentation_test", "android_library", "android_local_test", "shared_lab_android_device")
load("//build_defs:config.bzl", "project_path")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

# Generates the Kotlin JNI bridge and typed UpbNode value class from layout.proto
# at build time.
genrule(
    name = "generate_kotlin_node_accessors",
    srcs = [
        "//protocol:layout.proto",
        "//core:src/c_node_tree.rs",
        "//core:src/c_fast_text_and_scene.rs",
        "//core:src/entity_arena.rs",
        "//client/ios/swiftui:sdk/UpbTree.swift",
        "//client/ios/swiftui:sdk/UpbTreeControls.swift",
    ],
    outs = [
        "sdk/src/com/google/aetherux/render/UpbNodeBridge.kt",
        "sdk/src/com/google/aetherux/render/UpbNode.kt",
    ],
    cmd = "$(execpath //tools:gen_node_accessors) " +
          "--proto $(execpath //protocol:layout.proto) " +
          "--rust_out $(@D)/unused_accessors.rs " +
          "--rust_c_out $(@D)/unused_c_accessors.rs " +
          "--kotlin_bridge_out $(execpath sdk/src/com/google/aetherux/render/UpbNodeBridge.kt) " +
          "--kotlin_node_out $(execpath sdk/src/com/google/aetherux/render/UpbNode.kt) " +
          "--swift_bridge_out $(@D)/unused_bridge.swift " +
          "--swift_node_out $(@D)/unused_node.swift " +
          "--handwritten_rust $(execpath //core:src/c_node_tree.rs) " +
          "--handwritten_rust $(execpath //core:src/c_fast_text_and_scene.rs) " +
          "--handwritten_rust $(execpath //core:src/entity_arena.rs) " +
          "--handwritten_swift $(execpath //client/ios/swiftui:sdk/UpbTree.swift) " +
          "--swift_enum_mirrors $(execpath //client/ios/swiftui:sdk/UpbTreeControls.swift)",
    tools = ["//tools:gen_node_accessors"],
)

exports_files([
    "BUILD",
    "cast/src/com/google/aetherux/cast/MediaCast.kt",
    "proguard-rules.pro",
    "push_fcm/src/com/google/aetherux/push/fcm/PushFcm.kt",
    "sdk/build.gradle.kts",
    "sdk/src/com/google/aetherux/render/CatalogIconPaths.kt",
])

filegroup(
    name = "sdk_sources",
    srcs = glob(["sdk/src/**/*.kt"]),
)

filegroup(
    name = "oss_sources",
    srcs = [
        "BUILD",
        "README.md",
        "proguard-rules.pro",
        "sdk/build.gradle.kts",
        "sdk/src/main/AndroidManifest.xml",
        "sdk/src/main/baseline-prof.txt",
        "sdk/src/main/res/xml/aether_share_paths.xml",
        "test/AndroidManifest.xml",
        "test/AppFunctionsAndroidManifest.xml",
        "test/appfunctions_manifest.json",
    ] + glob([
        "cast/src/**/*.kt",
        "device_benchmark/**",
        "push_fcm/src/**/*.kt",
        # The system camera module: Gradle builds only (see sdk/build.gradle.kts).
        "sdk/scanner/**/*.kt",
        # The optional viewfinder module, staged into apps by tools/scaffolder.py.
        "viewfinder/src/**/*.kt",
        "sdk/src/**/*.kt",
        "test/**/*.kt",
    ]),
)

# Opt-in Google Cast remote playback module (STATE_SEMANTICS.md §23 / §A.6 rule 2).
# Linked by `tools/scaffolder.py` only when `media.remote_playback` lists `"cast"`
# and the bundle uses `media_remote_playback`.
android_library(
    name = "aether_media_cast",
    srcs = glob(["cast/src/**/*.kt"]),
    deps = [
        ":aether_client_android_sdk",
    ],
)

# Opt-in Firebase Cloud Messaging push transport module (STATE_SEMANTICS.md §25 / §C.2).
# Linked when `notifications` is enabled with Android transport `"fcm"` (the default).
android_library(
    name = "aether_push_fcm",
    srcs = glob(["push_fcm/src/**/*.kt"]),
    deps = [
        ":aether_client_android_sdk",
        "//deps/java:androidx_core",
        "//deps/java:kotlinx_coroutines_jvm",
    ],
)

android_library(
    name = "aether_client_android_sdk",
    srcs = [
        ":generate_kotlin_node_accessors",
        ":sdk_sources",
    ],
    # ART baseline profile for the SDK's hot code, generated on the emulator (see the file header
    # and README "Baseline profile"). Every android_binary that depends on this library merges it,
    # with the AndroidX/Compose AAR profiles, into assets/dexopt/baseline.prof; Gradle picks up the
    # same file as src/main/baseline-prof.txt.
    baseline_profiles = ["sdk/src/main/baseline-prof.txt"],
    custom_package = "com.google.aetherux.render",
    exports_manifest = True,
    manifest = "sdk/src/main/AndroidManifest.xml",
    proguard_specs = ["proguard-rules.pro"],
    resource_files = glob(["sdk/src/main/res/**"]),
    deps = [
        # ActivityResultContracts, for ActivityResultFilePickerAdapter. Reachable transitively via
        # activity/compose, but named directly because strict deps will not accept that.
        "//deps/java:androidx_activity",
        "//deps/java:androidx_activity_compose",
        "//deps/java:androidx_appcompat",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:androidx_core",
        # ExploreByTouchHelper, the virtual a11y tree of flat canvas items (PerfFlags.flatCanvasLists).
        "//deps/java:androidx_customview",
        "//deps/java:androidx_lifecycle_common",
        "//deps/java:androidx_lifecycle_runtime",
        "//deps/java:androidx_lifecycle_viewmodel",
        # The flat canvas list host (PerfFlags.flatCanvasLists, FlatCanvasHost.kt).
        "//deps/java:androidx_recyclerview",
        "//deps/java:androidx_savedstate",
        # WebViewCompat.startUpWebView, for MediaPrewarm.
        "//deps/java:androidx_webkit",
        # Jetpack Compose UI toolkit libs
        "//deps/java:androidx_compose_animation",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_material3",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:kotlinx_coroutines_jvm",
    ],
)

# Type-checks the system camera module (sdk/scanner/, shipped by Gradle only) and the optional
# viewfinder module (viewfinder/) against the SDK, CameraX, and test-only Play services / ML Kit
# signatures.
android_library(
    name = "scanner_typecheck",
    testonly = True,
    srcs = glob([
        "scanner_stubs/*.kt",
        "sdk/scanner/**/*.kt",
        "viewfinder/src/**/*.kt",
    ]),
    disable_lint_checks = [
        "PackageName",
        "TopLevelName",
        # The stubs mirror the real API shapes.
        "ClassShouldBeObject",
    ],
    tags = [
        "no-android-lint",
        "no_android_lint",
    ],
    deps = [
        ":aether_client_android_sdk",
        "//compilers/compose:codescanner_typecheck_stubs",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_annotation",
        "//deps/java:androidx_camera_camera2",
        "//deps/java:androidx_camera_core",
        "//deps/java:androidx_camera_lifecycle",
        "//deps/java:androidx_camera_view",
        "//deps/java:androidx_core",
        "//deps/java:androidx_lifecycle_common",
        "//deps/java:listenablefuture",
    ],
)

# Materializes the full transitive dependency closure of `aether_client_android_sdk`
# so `//tools:run_web_runtime_test` can verify at build-graph level that only UPB
# wire accessors (never Java/Kotlin protobuf runtimes) enter the shipped SDK.
genquery(
    name = "aether_client_android_sdk_deps_query",
    testonly = True,
    expression = "deps(//client/android/compose:aether_client_android_sdk)",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = [":aether_client_android_sdk"],
)

# (Removed dead, unused Python binding finder targets)

# Links the screens the client tests mount (`com.google.aetherux.TestLinker`).
android_library(
    name = "aether_test_linker_lib",
    testonly = True,
    srcs = [
        "test/MainLooperDrainRule.kt",
        "test/TestLinker.kt",
    ],
    deps = [
        ":aether_client_android_sdk",
        "//client/android/devtools:aether_devtools_android",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_library(
    name = "aether_client_android_test_lib",
    testonly = True,
    srcs = [
        "test/AetherBundleRunnerTest.kt",
        "test/AetherHostActionPolicyTest.kt",
        "test/AetherHostCommandTest.kt",
        "test/AetherHostLayoutParityTest.kt",
        "test/AetherHostLocaleTest.kt",
        "test/AetherHostPlatformTest.kt",
        "test/AetherHostServerActionTest.kt",
        "test/AetherHostTest.kt",
        "test/AetherHostTestBase.kt",
        "test/AetherHostTestSupport.kt",
        "test/AetherHostTextAndSnapshotTest.kt",
        "test/AetherHostTypedFieldTest.kt",
        "test/AgentToolsTest.kt",
        "test/AuthTest.kt",
        "test/LayoutStreamTest.kt",
        "test/LifecycleScopesTest.kt",
        "test/McpAppHostTest.kt",
        "test/OfflineQueueTest.kt",
        "test/OutOfFlowLayoutTest.kt",
    ],
    deps = [
        ":aether_client_android_sdk",
        ":aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_appcompat",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material3",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:androidx_core",
        "//deps/java:androidx_test_monitor",
        "//deps/java:junit",
        "//deps/java:kotlinx_coroutines_jvm",
        "//deps/java:robolectric",
        "//deps/java:screendiffing_compose",
        "//deps/java:screendiffing_espresso",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_local_test(
    name = "aether_client_android_test",
    size = "large",
    data = [
        "test/05_compiled.pb",
        "test/10_compiled.pb",
        "test/test_bundle.pb",
        ":sdk_sources",
        "//client/core/android:aether_client_core_shared",
        # `libaether_devtools.so`, which links the screens the tests build (TestLinker.kt).
        "//client/android/devtools:aether_devtools",
        "//compilers/jsx:route_goldens_native",
        "//client/core/android:testdata",
        "//compilers/jsx:route_goldens",
        # Declarative transition vectors (`transitionsMatchTheSharedVectors`, §17), springs (§30)
        # and gesture physics (`gesturePhysicsMatchesTheSharedVectors`, §31).
        "//conformance:testdata/collapsing_header_vectors.json",
        "//conformance:testdata/sheet_detent_vectors.json",
        "//conformance:testdata/range_slider_vectors.json",
        "//conformance:testdata/gesture_vectors.json",
        "//conformance:testdata/spring_vectors.json",
        "//conformance:testdata/transition_vectors.json",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    shard_count = 4,
    tags = ["local"],
    test_class = "com.google.aetherux.AetherHostTest",
    deps = [
        ":aether_client_android_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# Agent tools (`AgentTools.kt`), on its own so the main suite's shards stay as they are.
android_local_test(
    name = "aether_agent_tools_test",
    size = "medium",
    data = [
        "//client/core/android:aether_client_core_shared",
        # `libaether_devtools.so`, which links the screens the tests build (TestLinker.kt).
        "//client/android/devtools:aether_devtools",
        "//conformance:testdata/agent_tools_corpus.json",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.AgentToolsTest",
    deps = [
        ":aether_client_android_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# Out-of-flow children, scrolling rows and column buttons, against boxes measured in Chrome.
android_local_test(
    name = "aether_out_of_flow_layout_test",
    size = "medium",
    data = [
        "//client/core/android:aether_client_core_shared",
        # `libaether_devtools.so`, which links the screens the tests build (TestLinker.kt).
        "//client/android/devtools:aether_devtools",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.OutOfFlowLayoutTest",
    deps = [
        ":aether_client_android_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

android_local_test(
    name = "aether_bundle_runner_test",
    size = "medium",
    data = [
        "test/test_bundle.pb",
        "//client/core/android:aether_client_core_shared",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android"),
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.AetherBundleRunnerTest",
    deps = [
        ":aether_client_android_test_lib",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

genrule(
    name = "generate_test_app_functions",
    testonly = True,
    srcs = ["test/appfunctions_manifest.json"],
    outs = ["test/generated/com/google/aetherux/generated/AetherAppFunctions.kt"],
    cmd = "$(execpath //tools:agent_tools_codegen_bin) " +
          "--manifest $(execpath test/appfunctions_manifest.json) " +
          "--kotlin_out $@",
    tools = ["//tools:agent_tools_codegen_bin"],
)

android_library(
    name = "aether_app_functions_test_lib",
    testonly = True,
    srcs = [
        "test/AppFunctionsRobolectricTest.kt",
        ":generate_test_app_functions",
    ],
    manifest = "test/AppFunctionsAndroidManifest.xml",
    deps = [
        ":aether_client_android_sdk",
        ":aether_client_android_test_lib",
        ":aether_test_linker_lib",
        "//deps/java:androidx_appfunctions",
        "//deps/java:androidx_appfunctions_compiler",  # unuseddeps: keep buildcleaner: keep
        "//deps/java:androidx_appfunctions_testing",
        "//deps/java:androidx_test_core",
        "//deps/java:junit",
        "//deps/java:kotlinx_coroutines_jvm",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

# KSP-compiled AppFunctions (`AetherAppFunctions.kt`) + `AppFunctionTestRule` end-to-end test.
android_local_test(
    name = "aether_app_functions_robolectric_test",
    size = "medium",
    data = [
        "//client/android/devtools:aether_devtools",
        "//client/core/android:aether_client_core_shared",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AppFunctionsAndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.AppFunctionsRobolectricTest",
    deps = [
        ":aether_app_functions_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# The same suite with PerfFlags.flatCanvasLists on (flat canvas list path).
android_local_test(
    name = "aether_client_android_flat_canvas_test",
    size = "large",
    data = [
        "test/05_compiled.pb",
        "test/10_compiled.pb",
        "test/test_bundle.pb",
        ":sdk_sources",
        "//client/core/android:aether_client_core_shared",
        # `libaether_devtools.so`, which links the screens the tests build (TestLinker.kt).
        "//client/android/devtools:aether_devtools",
        "//compilers/jsx:route_goldens_native",
        "//client/core/android:testdata",
        "//compilers/jsx:route_goldens",
        # Declarative transition vectors (`transitionsMatchTheSharedVectors`, §17), springs (§30)
        # and gesture physics (`gesturePhysicsMatchesTheSharedVectors`, §31).
        "//conformance:testdata/collapsing_header_vectors.json",
        "//conformance:testdata/sheet_detent_vectors.json",
        "//conformance:testdata/range_slider_vectors.json",
        "//conformance:testdata/gesture_vectors.json",
        "//conformance:testdata/spring_vectors.json",
        "//conformance:testdata/transition_vectors.json",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
        "-Daether.flatCanvasLists=true",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    shard_count = 4,
    tags = ["local"],
    test_class = "com.google.aetherux.AetherHostTest",
    deps = [
        ":aether_client_android_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# RGBA raster parity: golden-route fingerprints, LTR vs RTL, the shared text-free Visual Style Zoo
# golden, and flat canvas vs native tree. See the header of test/RenderParityTest.kt.
android_library(
    name = "aether_render_parity_test_lib",
    testonly = True,
    srcs = ["test/RenderParityTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        ":aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "aether_render_parity_test",
    size = "large",
    data = [
        "test/raster_fingerprints.json",
        "//client/android/devtools:aether_devtools",
        "//client/core/android:aether_client_core_shared",
        "//client/core/android:testdata",
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/flat_canvas_render_allowlist.json",
        "//conformance:testdata/flex_layout_corpus.json",
        "//conformance:testdata/golden_routes_rgba.json",
        "//conformance:testdata/visual_style_zoo_corpus.json",
        "//conformance:testdata/visual_style_zoo_rgba.json",
        "//core:hermetic_test_fonts",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.RenderParityTest",
    deps = [
        ":aether_render_parity_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# Tap-level interaction tests over the real compiled aetherux lessons, with mid-flow screenshots.
# The Android counterpart of the Flutter SDK's route_interaction_test. See the header of
# test/LessonInteractionTest.kt.
android_library(
    name = "aether_lesson_interaction_test_lib",
    testonly = True,
    srcs = ["test/LessonInteractionTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        ":aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_geometry",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "aether_lesson_interaction_test",
    size = "large",
    data = [
        "//apps/aetherux:corpus_sources",
        "//client/android/devtools:aether_devtools",
        "//client/core/android:aether_client_core_shared",
        "//compilers/jsx:route_goldens_native",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.LessonInteractionTest",
    deps = [
        ":aether_lesson_interaction_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# Cross-platform accessibility-tree conformance against conformance/testdata/a11y_conformance_corpus.json,
# standard tree and flat canvas. See the header of test/A11yConformanceTest.kt.
android_library(
    name = "aether_a11y_conformance_test_lib",
    testonly = True,
    srcs = ["test/A11yConformanceTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        ":aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "aether_a11y_conformance_test",
    size = "large",
    data = [
        "//client/android/devtools:aether_devtools",
        "//client/core/android:aether_client_core_shared",
        "//client/core/android:testdata",
        "//conformance:testdata/a11y_conformance_allowlist.json",
        "//conformance:testdata/a11y_conformance_corpus.json",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.A11yConformanceTest",
    deps = [
        ":aether_a11y_conformance_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# Phase 3B typed-field parity tests for the ComponentRegistry builders (inputs,
# buttons, links/prefetch, sliders, pickers, semantic typography).
android_library(
    name = "aether_component_registry_test_lib",
    testonly = True,
    srcs = [
        "test/ComponentRegistryActionAndLazyViewTest.kt",
        "test/ComponentRegistryBuilderTest.kt",
        "test/ComponentRegistryBuiltInNodeTypeTest.kt",
        "test/ComponentRegistryCustomComponentTest.kt",
        "test/ComponentRegistryFlatHostTest.kt",
        "test/ComponentRegistryLazyScrollTest.kt",
        "test/ComponentRegistryMediaAndScrollTest.kt",
        "test/ComponentRegistryScrollLinkTest.kt",
        "test/ComponentRegistryTest.kt",
        "test/ComponentRegistryTestBase.kt",
        "test/FormExtrasTest.kt",
    ],
    deps = [
        ":aether_client_android_sdk",
        ":aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_foundation",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_material3",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_graphics",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_compose_ui_unit",
        "//deps/java:junit",
        "//deps/java:kotlinx_coroutines_jvm",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_local_test(
    name = "aether_component_registry_test",
    size = "large",
    data = [
        "//client/core/android:aether_client_core_shared",
        # `libaether_devtools.so`, which links the screens the tests build (TestLinker.kt).
        "//client/android/devtools:aether_devtools",
        "//compilers/jsx:route_goldens_native",
        "//client/core/android:testdata",
        "//compilers/jsx:route_goldens",
        "//compilers/md:screen_goldens",
        "//conformance:testdata/lazy_scroll_plans.json",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    shard_count = 2,
    tags = ["local"],
    test_class = "com.google.aetherux.ComponentRegistryTest",
    deps = [
        ":aether_component_registry_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# Flat host tap pipeline (FlatNodeActions) and virtual accessibility tree (FlatA11yHelper),
# checked against the Compose renderer.
android_library(
    name = "aether_flat_node_actions_test_lib",
    testonly = True,
    srcs = ["test/FlatNodeActionsTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        ":aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_core",
        "//deps/java:androidx_customview",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_local_test(
    name = "aether_flat_node_actions_test",
    size = "large",
    data = [
        "//client/core/android:aether_client_core_shared",
        # `libaether_devtools.so`, which links the screens the tests build (TestLinker.kt).
        "//client/android/devtools:aether_devtools",
        "//compilers/jsx:route_goldens_native",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.FlatNodeActionsTest",
    deps = [
        ":aether_flat_node_actions_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# Pure UPB arena vertical slice.
#
# Kept separate from `aether_client_android_test` because that target exercises
# the full ComponentRegistry renderer, whereas this target focuses on whether
# the arena vertical slice works end to end.
android_library(
    name = "aether_upb_slice_test_lib",
    testonly = True,
    srcs = ["test/UpbSliceTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        ":aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "aether_upb_slice_test",
    size = "large",
    data = [
        "//client/core/android:aether_client_core_shared",
        # `libaether_devtools.so`, which links the screens the tests build (TestLinker.kt).
        "//client/android/devtools:aether_devtools",
        "//compilers/jsx:route_goldens_native",
        "//client/core/android:testdata",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.UpbSliceTest",
    deps = [
        ":aether_upb_slice_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# Cross-platform behavioral conformance corpus (`conformance/testdata/client_behavior_corpus.json`).
android_library(
    name = "aether_client_conformance_test_lib",
    testonly = True,
    srcs = ["test/ClientConformanceTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        "//deps/java:androidx_core",
        "//deps/java:junit",
        "//deps/java:kotlinx_coroutines_jvm",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_local_test(
    name = "aether_client_conformance_test",
    size = "medium",
    data = [
        "//client/core/android:aether_client_core_shared",
        "//conformance:testdata/client_behavior_corpus.json",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.ClientConformanceTest",
    deps = [
        ":aether_client_conformance_test_lib",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# The shared animation playback (`Playback`) against the corpus the core,
# web and iOS playbacks run (`conformance/testdata/playback_corpus.json`).
# Pure Kotlin: no native core library.
android_library(
    name = "playback_test_lib",
    testonly = True,
    srcs = ["test/PlaybackTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

# The media session arbiter against the corpus the core, web and iOS arbiters run
# (`conformance/testdata/media_session_corpus.json`), the policy clamp and the
# session routing (STATE_SEMANTICS.md §23). Pure Kotlin: no native core library.
android_library(
    name = "media_session_arbiter_test_lib",
    testonly = True,
    srcs = ["test/MediaSessionArbiterTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        ":aether_media_cast",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "media_session_arbiter_test",
    size = "small",
    data = ["//conformance:testdata/media_session_corpus.json"],
    manifest = "test/AndroidManifest.xml",
    test_class = "com.google.aetherux.render.MediaSessionArbiterTest",
    deps = [":media_session_arbiter_test_lib"],
)

# Push notifications runtime, intent tap-routing corpus, permission flow, authenticated
# registration, and FCM module unit tests (STATE_SEMANTICS.md §25).
android_library(
    name = "notifications_test_lib",
    testonly = True,
    srcs = ["test/NotificationsTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        ":aether_push_fcm",
        ":aether_test_linker_lib",
        "//deps/java:androidx_core",
        "//deps/java:junit",
        "//deps/java:kotlinx_coroutines_jvm",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_local_test(
    name = "notifications_test",
    size = "medium",
    data = [
        "//client/android/devtools:aether_devtools",
        "//client/core/android:aether_client_core_shared",
        "//conformance:testdata/notifications_tap_routing_corpus.json",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.NotificationsTest",
    deps = [
        ":notifications_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

android_library(
    name = "native_view_props_test_lib",
    testonly = True,
    srcs = ["test/NativeViewPropsTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

# The SDK's keyed entity-list diff (KeyedEntityListSync). Pure Kotlin.
android_library(
    name = "keyed_entity_list_sync_test_lib",
    testonly = True,
    srcs = ["test/KeyedEntityListSyncTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "keyed_entity_list_sync_test",
    size = "small",
    manifest = "test/AndroidManifest.xml",
    test_class = "com.google.aetherux.KeyedEntityListSyncTest",
    deps = [":keyed_entity_list_sync_test_lib"],
)

android_local_test(
    name = "native_view_props_test",
    size = "small",
    manifest = "test/AndroidManifest.xml",
    test_class = "com.google.aetherux.NativeViewPropsTest",
    deps = [":native_view_props_test_lib"],
)

android_local_test(
    name = "playback_test",
    size = "small",
    data = ["//conformance:testdata/playback_corpus.json"],
    manifest = "test/AndroidManifest.xml",
    test_class = "com.google.aetherux.PlaybackTest",
    deps = [":playback_test_lib"],
)

# Fails when the SDK compares `custom_type` with a string literal: built-ins dispatch by NodeType.
android_library(
    name = "custom_type_lint_test_lib",
    testonly = True,
    srcs = ["test/CustomTypeLintTest.kt"],
    deps = [
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "custom_type_lint_test",
    size = "small",
    data = [":sdk_sources"],
    manifest = "test/AndroidManifest.xml",
    test_class = "com.google.aetherux.CustomTypeLintTest",
    deps = [":custom_type_lint_test_lib"],
)

# Acceptance gates of the reactive model: a data update keeps every handle and
# the tree generation (G1) and recomposes exactly the nodes it changed (G2).
android_library(
    name = "aether_reactive_update_test_lib",
    testonly = True,
    srcs = ["test/ReactiveUpdateTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        ":aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_local_test(
    name = "aether_reactive_update_test",
    size = "large",
    data = [
        "//client/core/android:aether_client_core_shared",
        # `libaether_devtools.so`, which links the screens the tests build (TestLinker.kt).
        "//client/android/devtools:aether_devtools",
        "//compilers/jsx:route_goldens_native",
        "//client/core/android:testdata",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.ReactiveUpdateTest",
    deps = [
        ":aether_reactive_update_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# Client Render latency benchmark suite across all golden route protos.
#
# The harness holds the whole measurement (structural pass, timed pass, JSON) and
# is shared by the Robolectric runner below and the emulator runner in
# device_benchmark/, so both measure through the same code path.
android_library(
    name = "aether_render_benchmark_harness_lib",
    testonly = True,
    srcs = ["test/RenderBenchmarkHarness.kt"],
    deps = [
        ":aether_client_android_sdk",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:truth",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_library(
    name = "aether_client_render_benchmark_test_lib",
    testonly = True,
    srcs = ["test/ClientRenderBenchmarkTest.kt"],
    deps = [
        ":aether_client_android_sdk",
        ":aether_render_benchmark_harness_lib",
        ":aether_test_linker_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:junit",
        "//deps/java:robolectric",
        "//deps/java:truth",
    ],
)

android_local_test(
    name = "aether_client_render_benchmark_test",
    size = "large",
    data = [
        "//client/core/android:aether_client_core_shared",
        # `libaether_devtools.so`, which links the screens the tests build (TestLinker.kt).
        "//client/android/devtools:aether_devtools",
        "//compilers/jsx:route_goldens_native",
        "//client/core/android:testdata",
        "//compilers/jsx:route_goldens",
    ],
    env = {"AETHER_BYPASS_VERSION_CHECK": "1"},
    jvm_flags = [
        "-Djava.library.path=" + project_path("client/core/android") + ":" + project_path("client/android/devtools"),
        "-Drobolectric.graphicsMode=NATIVE",
    ],
    local = 1,
    manifest = "test/AndroidManifest.xml",
    tags = ["local"],
    test_class = "com.google.aetherux.ClientRenderBenchmarkTest",
    deps = [
        ":aether_client_render_benchmark_test_lib",
        "//client/android/devtools:aether_devtools_cc",
        "//client/core/android:aether_client_core_shared_cc",
    ],
)

# --- Emulator (ART) Client Render benchmark -----------------------------------
#
# Same RenderBenchmarkHarness as above, run on ART in an x86_64 emulator so JNI
# annotations and the real frame loop apply. Not for TAP: it is a benchmark, it
# needs a KVM executor, and emulator numbers are still not device numbers.
#
#   bazel test -c opt //client/android/compose:aether_client_render_device_benchmark
#
# The JSON lands in the test's undeclared outputs as android_render_benchmark.json.

_DEVICE_BENCHMARK_ROUTES = [
    "search_dashboard",
    "00_overview_hub",
    "01_layout_fundamentals",
    "02_interactive_states",
    "03_design_tokens_theming",
    "04_navigation_routing",
    "05_scroll_repeating_feeds",
    "06_gestures_animations",
    "07_vector_canvas",
    "08_rich_third_party_views",
    "09_todomvc",
    "10_device_integrations",
    "11_inpage_navigation",
    "12_streaming_ssr",
    "13_component_gallery",
    "14_offline",
    "15_async_resources",
    "16_entities",
    "rtl_layout_parity",
]

# Flattens the golden routes, linked as a shipped client receives them (`route_goldens_native`), into
# APK assets at routes/<name>.pb, plus their StyleTable at style_table.pb, which the runners load
# before the first mount.
genrule(
    name = "device_benchmark_route_assets",
    testonly = True,
    srcs = ["//compilers/jsx:route_goldens_native"],
    outs = ["device_benchmark/assets/style_table.pb"] + [
        "device_benchmark/assets/routes/%s.pb" % r
        for r in _DEVICE_BENCHMARK_ROUTES
    ],
    cmd = "mkdir -p $(RULEDIR)/device_benchmark/assets/routes && " +
          "for f in $(SRCS); do case $$f in " +
          "*/native/style_table.pb) cp $$f $(RULEDIR)/device_benchmark/assets/ ;; " +
          "*/native/aetherux/jsx/*.pb|*/native/search_dashboard.pb) " +
          "cp $$f $(RULEDIR)/device_benchmark/assets/routes/ ;; esac; done",
)

android_library(
    name = "aether_client_render_device_benchmark_lib",
    testonly = True,
    srcs = [
        "device_benchmark/ClientRenderColdMountBenchmark.kt",
        "device_benchmark/ClientRenderDeviceBenchmark.kt",
    ],
    manifest = "device_benchmark/AndroidManifest.xml",
    deps = [
        ":aether_client_android_sdk",
        ":aether_render_benchmark_harness_lib",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_test_ext_junit",
        "//deps/java:androidx_test_monitor",
        "//deps/java:junit",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_binary(
    name = "aether_client_render_device_benchmark_app",
    testonly = True,
    assets = [":device_benchmark_route_assets"],
    assets_dir = "device_benchmark/assets",
    manifest = "device_benchmark/AndroidManifest.xml",
    # Needed for the ART profile (assets/dexopt/baseline.prof and `_primary.prof`); the spec
    # leaves the code as is.
    proguard_specs = ["device_benchmark/proguard-benchmark.pgcfg"],
    deps = [
        ":aether_client_render_device_benchmark_lib",
        "//client/core/android:aether_client_core_shared_cc",
        "//deps/java:androidx_test_runner",
        "//deps/java:androidx_compose_ui_test_manifest",
        # ProfileInstallReceiver: lets aether_baseline_profile_ab install the APK's
        # assets/dexopt/baseline.prof on demand when the startup initializer is absent.
        "//deps/java:androidx_profileinstaller",
    ],
)

android_instrumentation_test(
    name = "aether_client_render_device_benchmark",
    size = "large",
    tags = [
        "manual",
        "notap",
    ],
    target_device = "//deps/platform:android_34_x86_64",
    test_app = ":aether_client_render_device_benchmark_app",
    test_class = "com.google.aetherux.ClientRenderDeviceBenchmark",
)

# --- Baseline profile A/B on the emulator -------------------------------------
#
# BaselineProfileAbDriver (its own package) sets the benchmark apps' compilation state over the
# shell and runs every measurement as a fresh `am instrument`: JIT only vs speed-profile with the
# full merged profile vs speed-profile with the AndroidX/Compose profiles only. See the driver's
# KDoc and README "Baseline profile".
#
#   bazel test -c opt //client/android/compose:aether_baseline_profile_ab
#   # regenerate sdk/src/main/baseline-prof.txt:
#   bazel test -c opt //client/android/compose:aether_baseline_profile_ab --test_arg=--instrumentation_options=aether_ab_mode=generate

# The benchmark app's merged profile minus every rule the SDK profile contributes (the prefixes in
# device_benchmark/make_baseline_profile.py; the AndroidX/Compose AAR profiles have none of them),
# i.e. what the app shipped before the SDK had a profile.
genrule(
    name = "device_benchmark_nosdkprofile_prof",
    testonly = True,
    srcs = [":aether_client_render_device_benchmark_app_primary.prof"],
    outs = ["device_benchmark/nosdkprofile/baseline-prof.txt"],
    cmd = "grep -v -e 'com/google/aetherux/' $< > $@",
    # Built with the app that uses it (the open-source build builds apps on
    # request only).
    tags = ["manual"],
)

android_binary(
    name = "aether_client_render_device_benchmark_app_nosdkprofile",
    testonly = True,
    assets = [":device_benchmark_route_assets"],
    assets_dir = "device_benchmark/assets",
    baseline_profiles_override = [":device_benchmark_nosdkprofile_prof"],
    manifest = "device_benchmark/nosdkprofile/AndroidManifest.xml",
    proguard_specs = ["device_benchmark/proguard-benchmark.pgcfg"],
    deps = [
        ":aether_client_render_device_benchmark_lib",
        "//client/core/android:aether_client_core_shared_cc",
        "//deps/java:androidx_compose_ui_test_manifest",
        "//deps/java:androidx_profileinstaller",
        "//deps/java:androidx_test_runner",
    ],
)

android_library(
    name = "aether_baseline_profile_ab_driver_lib",
    testonly = True,
    srcs = [
        "device_benchmark/driver/BaselineProfileAbDriver.kt",
        "device_benchmark/driver/Google3InstrumentationTestRunner.kt",
    ],
    manifest = "device_benchmark/driver/AndroidManifest.xml",
    deps = [
        "//deps/java:androidx_test_ext_junit",
        "//deps/java:androidx_test_monitor",
        "//deps/java:androidx_test_runner",
        "//deps/java:junit",
    ],
)

android_binary(
    name = "aether_baseline_profile_ab_driver_app",
    testonly = True,
    manifest = "device_benchmark/driver/AndroidManifest.xml",
    deps = [
        ":aether_baseline_profile_ab_driver_lib",
        "//deps/java:androidx_test_runner",
    ],
)

android_instrumentation_test(
    name = "aether_baseline_profile_ab",
    size = "enormous",
    support_apps = [
        ":aether_client_render_device_benchmark_app",
        ":aether_client_render_device_benchmark_app_nosdkprofile",
    ],
    tags = [
        "manual",
        "notap",
    ],
    target_device = "//deps/platform:android_34_x86_64",
    test_app = ":aether_baseline_profile_ab_driver_app",
    test_class = "com.google.aetherux.BaselineProfileAbDriver",
)

# --- On-device FastText vs Compose Text parity ---------------------------------
#
# FastTextParityDeviceTest mounts one TEXT node per row (golden route strings, emoji sequences,
# per-locale CJK, parity-zoo bidi rows) and compares its FastText size with Compose's layout of the
# same text and style, with PerfFlags.fastTextFontFallback off and on. Emulators for APIs 31,
# 33 and 35, and a shared-lab Pixel 8 (Mobile Harness):
#
#   bazel test --config=android_x86_64 //client/android/compose:aether_fast_text_parity_api35_test
#   bazel test --config=android_arm64 //client/android/compose:aether_fast_text_parity_pixel_8_test
#
# Rows are logged as FT_PARITY lines; fast_text_parity.json lands in the undeclared outputs.

android_library(
    name = "aether_fast_text_parity_device_test_lib",
    testonly = True,
    srcs = ["device_benchmark/parity/FastTextParityDeviceTest.kt"],
    manifest = "device_benchmark/parity/AndroidManifest.xml",
    deps = [
        ":aether_client_android_sdk",
        "//deps/java:androidx_activity",
        "//deps/java:androidx_compose_foundation_layout",
        "//deps/java:androidx_compose_runtime",
        "//deps/java:androidx_compose_ui",
        "//deps/java:androidx_compose_ui_test",
        "//deps/java:androidx_compose_ui_test_junit4",
        "//deps/java:androidx_compose_ui_text",
        "//deps/java:androidx_test_ext_junit",
        "//deps/java:androidx_test_monitor",
        "//deps/java:junit",
        "//protocol/wire:upb_kotlin_proto",
    ],
)

android_binary(
    name = "aether_fast_text_parity_device_test_app",
    testonly = True,
    manifest = "device_benchmark/parity/AndroidManifest.xml",
    deps = [
        ":aether_fast_text_parity_device_test_lib",
        "//client/core/android:aether_client_core_shared_cc",
        "//deps/java:androidx_compose_ui_test_manifest",
        "//deps/java:androidx_test_runner",
    ],
)

[
    android_instrumentation_test(
        name = "aether_fast_text_parity_api%d_test" % api,
        size = "large",
        tags = [
            "manual",
            "notap",
        ],
        target_device = "//deps/platform:android_%d_x86_64" % api,
        test_app = ":aether_fast_text_parity_device_test_app",
        test_class = "com.google.aetherux.FastTextParityDeviceTest",
    )
    for api in [
        31,
        33,
        35,
    ]
]

shared_lab_android_device(
    name = "fast_text_parity_pixel_8",
    models = ["pixel 8"],
)

android_instrumentation_test(
    name = "aether_fast_text_parity_pixel_8_test",
    size = "large",
    tags = [
        "local",
        "manual",
        "notap",
    ],
    target_device = ":fast_text_parity_pixel_8",
    test_app = ":aether_fast_text_parity_device_test_app",
    test_class = "com.google.aetherux.FastTextParityDeviceTest",
)
