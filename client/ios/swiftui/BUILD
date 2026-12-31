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

# SwiftUI library targets for the AetherUX iOS client.

load("//build_defs:apple.bzl", "ios_unit_test", "macos_unit_test", "swift_library")
load("//build_defs:python.bzl", "py_test")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files([
    "BUILD",
    "README.md",
    "cast/MediaCast.swift",
    # Read by //...:core:generate_node_accessors for hand-written symbol parity.
    "sdk/UpbTree.swift",
    # Read by //...:core:generate_node_accessors for proto enum mirror parity.
    "sdk/UpbTreeControls.swift",
])

filegroup(
    name = "oss_sources",
    srcs = [
        "BUILD",
        "README.md",
    ] + glob([
        "cast/**/*.swift",
        "sdk/**/*.swift",
        "test/**/*.py",
        "test/**/*.swift",
    ]),
)

# The SDK's Swift sources, generated ones included. The React Native pod compiles them into one
# module with the core's bindings (bindings/react_native:stage_native_sdk_test checks they merge).
filegroup(
    name = "sdk_swift_sources",
    srcs = glob(["sdk/*.swift"]) + [":generate_swift_node_accessors"],
)

# Generates the Swift C ABI bridge and typed UpbNode struct from layout.proto
# at build time.
genrule(
    name = "generate_swift_node_accessors",
    srcs = [
        "//protocol:layout.proto",
        "//core:src/c_node_tree.rs",
        "//core:src/c_fast_text_and_scene.rs",
        "//core:src/entity_arena.rs",
        "sdk/UpbTree.swift",
        "sdk/UpbTreeControls.swift",
    ],
    outs = [
        "sdk/UpbNodeBridge.swift",
        "sdk/UpbNode.swift",
    ],
    cmd = "$(execpath //tools:gen_node_accessors) " +
          "--proto $(execpath //protocol:layout.proto) " +
          "--rust_out $(@D)/unused_accessors.rs " +
          "--rust_c_out $(@D)/unused_c_accessors.rs " +
          "--kotlin_bridge_out $(@D)/unused_bridge.kt " +
          "--kotlin_node_out $(@D)/unused_node.kt " +
          "--swift_bridge_out $(execpath sdk/UpbNodeBridge.swift) " +
          "--swift_node_out $(execpath sdk/UpbNode.swift) " +
          "--handwritten_rust $(execpath //core:src/c_node_tree.rs) " +
          "--handwritten_rust $(execpath //core:src/c_fast_text_and_scene.rs) " +
          "--handwritten_rust $(execpath //core:src/entity_arena.rs) " +
          "--handwritten_swift $(execpath sdk/UpbTree.swift) " +
          "--swift_enum_mirrors $(execpath sdk/UpbTreeControls.swift)",
    tools = ["//tools:gen_node_accessors"],
)

# Consolidated Swift library compiling the Canvas SwiftUI renderer natively.
#
# `tags = ["manual"]`: the Swift libraries are only meaningful under the iOS configuration the
# `ios_unit_test` targets below apply (Apple SDK, simulator platform). A wildcard build on the k8
# host configuration would fail on the Apple frameworks. The `ios_unit_test` targets are *not*
# manual, so `bazel test //client/ios/...` still builds and
# runs everything through them.
#
# `swift.enable_v6`: the SDK compiles in the Swift 6 language mode (strict concurrency checking is
# an error, not a warning). Shared state is either actor-isolated or wrapped in a lock and marked
# `@unchecked Sendable`; the handful of `nonisolated(unsafe)` globals are the crash-signal
# machinery, which must be plain memory the handler can read without the runtime.
swift_library(
    name = "aether_client_ios_sdk_lib",
    srcs = [
        "sdk/ActionDispatcher.swift",
        "sdk/AetherBundleRunner.swift",
        "sdk/AetherHost.swift",
        "sdk/Auth.swift",
        "sdk/BlobRegistry.swift",
        "sdk/BoxModelModifiers.swift",
        "sdk/CachedImage.swift",
        "sdk/Canvas2D.swift",
        "sdk/ClientProtocol.swift",
        "sdk/CollapsingHeader.swift",
        "sdk/SheetDetents.swift",
        "sdk/RangeSlider.swift",
        "sdk/ComponentRegistry.swift",
        "sdk/ExperimentUtils.swift",
        "sdk/FastText.swift",
        "sdk/FlatCanvasHost.swift",
        "sdk/FlatHostView.swift",
        "sdk/FlatNodeActions.swift",
        "sdk/FlatScene.swift",
        "sdk/FlatScenePrefetcher.swift",
        "sdk/FlatSceneReplayer.swift",
        "sdk/FlatSceneVisibility.swift",
        "sdk/FlatScreenView.swift",
        "sdk/FlexLayout.swift",
        "sdk/Fonts.swift",
        "sdk/ForeignOrigin.swift",
        "sdk/FormComponents.swift",
        "sdk/GesturePhysics.swift",
        "sdk/HostEvents.swift",
        "sdk/Intents.swift",
        "sdk/InteractionEvent.swift",
        "sdk/KeyedEntityListSync.swift",
        "sdk/LayoutBoundsProbe.swift",
        "sdk/LayoutComponents.swift",
        "sdk/LayoutResponseHeader.swift",
        "sdk/LayoutStream.swift",
        "sdk/LazyScroll.swift",
        "sdk/LazyViewLoading.swift",
        "sdk/LifecycleScopes.swift",
        "sdk/McpAppHost.swift",
        "sdk/MediaComponents.swift",
        "sdk/MediaPrewarm.swift",
        "sdk/MediaSessionArbiter.swift",
        "sdk/MediaSessions.swift",
        "sdk/NativePlugins.swift",
        "sdk/NativeTextField.swift",
        "sdk/NativeViews.swift",
        "sdk/NavigationComponents.swift",
        "sdk/NodeAccessibility.swift",
        "sdk/NodeGestures.swift",
        "sdk/NodeInvalidation.swift",
        "sdk/NodeRenderer.swift",
        "sdk/NodeStyleModifiers.swift",
        "sdk/Notifications.swift",
        "sdk/OfflineQueue.swift",
        "sdk/PerfFlags.swift",
        "sdk/PinchRotateBridge.swift",
        "sdk/PlatformAdapters.swift",
        "sdk/PlatformShim.swift",
        "sdk/Playback.swift",
        "sdk/Registries.swift",
        "sdk/RichText.swift",
        "sdk/RoutePrefetch.swift",
        "sdk/RouteTrust.swift",
        "sdk/RuntimeEnv.swift",
        "sdk/RuntimeObserver.swift",
        "sdk/ScriptModules.swift",
        "sdk/ScrollComponents.swift",
        "sdk/ScrollLink.swift",
        "sdk/ScrollPrimitives.swift",
        "sdk/ScrollTransition.swift",
        "sdk/SecureStorage.swift",
        "sdk/SecurityPolicy.swift",
        "sdk/ServerAction.swift",
        "sdk/ShareFiles.swift",
        "sdk/Springs.swift",
        "sdk/SseClient.swift",
        "sdk/StateStore.swift",
        "sdk/StorageProvider.swift",
        "sdk/StyleResolver.swift",
        "sdk/Suspense.swift",
        "sdk/SystemCameraAdapter.swift",
        "sdk/TextComponents.swift",
        "sdk/Theme.swift",
        "sdk/TokenResolver.swift",
        "sdk/Transitions.swift",
        "sdk/UntrustedDialog.swift",
        "sdk/UpbNode.swift",
        "sdk/UpbNodeBridge.swift",
        "sdk/UpbTree.swift",
        "sdk/UpbTreeBindings.swift",
        "sdk/UpbTreeControls.swift",
        "sdk/UpbTreeLayout.swift",
        "sdk/UpbTreeProps.swift",
        "sdk/UpbTreeStyle.swift",
        "sdk/Visibility.swift",
        "sdk/VisualModifiers.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    module_name = "AetherUXSdk",
    tags = ["manual"],
    deps = [
        "//deps/apple:AVFoundation",
        "//deps/apple:AVKit",
        "//deps/apple:Combine",
        "//deps/apple:CoreGraphics",
        "//deps/apple:CoreHaptics",
        # Glyph shaping for the AE2D canvas renderer (Canvas2DView).
        "//deps/apple:CoreText",
        # SHA-256 for the image disk cache keys and OTA bundle verification.
        "//deps/apple:CryptoKit",
        # `backtrace(3)` and signal handling in RuntimeObserver.swift.
        "//deps/apple:Darwin",
        "//deps/apple:Foundation",
        # NWPathMonitor: the offline action queue drains when the network returns.
        "//deps/apple:Network",
        "//deps/apple:ImageIO",
        # Biometric prompt behind the `biometrics.authenticate` plugin.
        "//deps/apple:LocalAuthentication",
        "//deps/apple:MapKit",
        "//deps/apple:MediaPlayer",
        # CADisplayLink driving 120Hz canvas/SVG ticks.
        "//deps/apple:QuartzCore",
        "//deps/apple:os",
        "//deps/apple:SQLite3",
        "//deps/apple:SceneKit",
        # Keychain Services behind `Aether.secureStorage`.
        "//deps/apple:Security",
        "//deps/apple:SwiftUI",
        # UTType, for mapping script-supplied MIME types onto document picker filters.
        "//deps/apple:UniformTypeIdentifiers",
        "//deps/apple:UserNotifications",
        "//deps/apple:WebKit",
    ] + select({
        "//build_defs:macos": [
            "//client/core/macos:aether_client_core_swift_lib",
            "//deps/apple:AppKit",
        ],
        "//conditions:default": [
            # Point cleanly to the isolated, conflict-free Swift module package!
            "//client/core/ios:aether_client_core_swift_lib",
            "//deps/apple:UIKit",
            # DataScannerViewController behind the system QR scanner (SystemCameraAdapter.swift).
            "//deps/apple:VisionKit",
        ],
    }),
)

# Materializes the transitive dependency closure of `aether_client_ios_sdk_lib` so
# `//tools:run_web_runtime_test` can verify at
# build-graph level that no protobuf runtime (SwiftProtobuf, generated `AetherProtocol`)
# enters the shipped SDK. Mirrors `aether_client_android_sdk_deps_query`.
genquery(
    name = "aether_client_ios_sdk_deps_query",
    testonly = True,
    expression = "deps(//client/ios/swiftui:aether_client_ios_sdk_lib)",
    opts = [
        "--noimplicit_deps",
        "--notool_deps",
    ],
    scope = [":aether_client_ios_sdk_lib"],
)

# Opt-in Google Cast module (§A.6 rule 2). Linked only when the app's `media.remote_playback`
# lists `"cast"` and the compiled bundle sets `MediaPolicy.remote_playback_used`.
swift_library(
    name = "MediaCast",
    srcs = [
        "cast/MediaCast.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    module_name = "MediaCast",
    tags = ["manual"],
    deps = [
        ":aether_client_ios_sdk_lib",
        "//deps/apple:AVFoundation",
        "//deps/apple:Foundation",
    ],
)

swift_library(
    name = "aether_client_ios_test_lib",
    testonly = 1,
    srcs = [
        "test/ActionSchedulerTest.swift",
        "test/AetherBundleRunnerTest.swift",
        "test/AetherHostControlsTest.swift",
        "test/AetherHostFormAndRouterTest.swift",
        "test/AetherHostMediaAndLocaleTest.swift",
        "test/AetherHostProtoCommandTest.swift",
        "test/AetherHostServerActionTest.swift",
        "test/AetherHostTest.swift",
        "test/AgentToolsTest.swift",
        "test/AuthTest.swift",
        "test/BuiltinNodeTypeTest.swift",
        "test/ClientConformanceTest.swift",
        "test/ClientProtocolTest.swift",
        "test/ClientProtocolTestSupport.swift",
        "test/FastTextParityTest.swift",
        "test/FlatNodeActionsTest.swift",
        "test/FlatSceneAndReplayerTest.swift",
        "test/ForeignOriginTest.swift",
        "test/InputAndThemeTest.swift",
        "test/InteractionEventsTest.swift",
        "test/LayoutStreamTest.swift",
        "test/LazyScrollTest.swift",
        "test/LazyViewTest.swift",
        "test/LifecycleHygieneTest.swift",
        "test/LifecycleScopesTest.swift",
        "test/MacOSAppKitParityTest.swift",
        "test/McpAppHostTest.swift",
        "test/MediaSessionArbiterTest.swift",
        "test/NotificationsTest.swift",
        "test/OfflineQueueTest.swift",
        "test/PlaybackTest.swift",
        "test/RenderFastPathTest.swift",
        "test/RenderInvalidationMemoTest.swift",
        "test/RenderInvalidationRestyleTest.swift",
        "test/RenderInvalidationSubtreeTest.swift",
        "test/RenderInvalidationTest.swift",
        "test/SecurityHardeningTest.swift",
        "test/SessionIsolationTest.swift",
        "test/SseClientTest.swift",
        "test/TestLinker.swift",
        "test/CollapsingHeaderTest.swift",
        "test/SheetDetentsTest.swift",
        "test/RangeSliderTest.swift",
        "test/GesturePhysicsTest.swift",
        "test/PinchRotateSessionTest.swift",
        "test/SpringTest.swift",
        "test/TransitionsTest.swift",
        "test/WindowedRepeaterTest.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":MediaCast",
        ":aether_client_ios_sdk_lib",
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//protocol:AetherProtocol",
        "//deps/apple:AVFoundation",
        "//deps/apple:Combine",
        "//deps/apple:CoreGraphics",
        "//deps/apple:Foundation",
        "//deps/apple:MediaPlayer",
        "//deps/apple:QuartzCore",
        # SQLite result codes for the StorageProvider corruption-recovery tests.
        "//deps/apple:SQLite3",
        "//deps/apple:SwiftUI",
        "//deps/apple:UniformTypeIdentifiers",
        # Hosting controllers and scroll views for the rendered LazyScroll tests.
        "//deps/apple:UIKit",
        "//deps/apple:UserNotifications",
        # WKWebView configuration checks in McpAppHostTest.
        "//deps/apple:WebKit",
        "//deps/apple:XCTest",
        "//deps/apple:SwiftProtobuf",
    ],
)

# Swift SwiftUI Unified Snapshot target executing remotely on Forge macOS/Simulator nodes!
ios_unit_test(
    name = "aether_client_ios_test",
    # The whole client suite on the simulator: about 3.5 minutes on a quiet runner, but the shared
    # macOS runner stalls the simulator for tens of seconds at a time (one run had single tests
    # take 50-110 s), which pushed both attempts past the default 300s with no test hanging.
    timeout = "long",
    data = [
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/agent_tools_corpus.json",
        "//conformance:testdata/client_behavior_corpus.json",
        "//conformance:testdata/lazy_scroll_plans.json",
        "//conformance:testdata/media_session_corpus.json",
        "//conformance:testdata/notifications_tap_routing_corpus.json",
        "//conformance:testdata/collapsing_header_vectors.json",
        "//conformance:testdata/sheet_detent_vectors.json",
        "//conformance:testdata/range_slider_vectors.json",
        "//conformance:testdata/gesture_vectors.json",
        "//conformance:testdata/playback_corpus.json",
        "//conformance:testdata/spring_vectors.json",
        "//conformance:testdata/transition_vectors.json",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    # Renders SwiftUI hierarchies in a key UIWindow (`makeKeyAndVisible`) and queries LaunchServices
    # (`UTType(filenameExtension:)`); standalone (`simctl spawn -s`) mode lacks backboardd and lsd.
    requires_booted_simulator = True,
    runner = "//deps/platform:ios_test_runner",
    # Runs the same suite as its twin in the same booted simulator, where both xctest processes
    # share one UserDefaults domain and one home directory: run concurrently, one's
    # `setSavedAppLocale` lands in the other's assertions. The resource (`.bazelrc`) runs them one
    # at a time.
    tags = [
        "ios",
        "resources:aether_ios_swiftui_suite:1",
    ],
    deps = [
        ":aether_client_ios_test_lib",
    ],
)

# The same suite with PerfFlags.flatCanvasLists and PerfFlags.fastText on.
ios_unit_test(
    name = "aether_client_ios_flat_canvas_test",
    # The whole client suite on the simulator: about 3.5 minutes on a quiet runner, but the shared
    # macOS runner stalls the simulator for tens of seconds at a time (one run had single tests
    # take 50-110 s), which pushed both attempts past the default 300s with no test hanging.
    timeout = "long",
    data = [
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/agent_tools_corpus.json",
        "//conformance:testdata/client_behavior_corpus.json",
        "//conformance:testdata/lazy_scroll_plans.json",
        "//conformance:testdata/media_session_corpus.json",
        "//conformance:testdata/notifications_tap_routing_corpus.json",
        "//conformance:testdata/collapsing_header_vectors.json",
        "//conformance:testdata/sheet_detent_vectors.json",
        "//conformance:testdata/range_slider_vectors.json",
        "//conformance:testdata/gesture_vectors.json",
        "//conformance:testdata/playback_corpus.json",
        "//conformance:testdata/spring_vectors.json",
        "//conformance:testdata/transition_vectors.json",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
        "AETHER_FLAT_CANVAS_LISTS": "1",
        "AETHER_FAST_TEXT": "1",
    },
    minimum_os_version = "18.0",
    # Renders SwiftUI hierarchies in a key UIWindow (`makeKeyAndVisible`) and queries LaunchServices
    # (`UTType(filenameExtension:)`); standalone (`simctl spawn -s`) mode lacks backboardd and lsd.
    requires_booted_simulator = True,
    runner = "//deps/platform:ios_test_runner",
    # Runs the same suite as its twin in the same booted simulator, where both xctest processes
    # share one UserDefaults domain and one home directory: run concurrently, one's
    # `setSavedAppLocale` lands in the other's assertions. The resource (`.bazelrc`) runs them one
    # at a time.
    tags = [
        "ios",
        "resources:aether_ios_swiftui_suite:1",
    ],
    deps = [
        ":aether_client_ios_test_lib",
    ],
)

swift_library(
    name = "aether_client_macos_test_lib",
    testonly = 1,
    srcs = [
        "test/ActionSchedulerTest.swift",
        "test/AetherBundleRunnerTest.swift",
        "test/AetherHostControlsTest.swift",
        "test/AetherHostFormAndRouterTest.swift",
        "test/AetherHostMediaAndLocaleTest.swift",
        "test/AetherHostProtoCommandTest.swift",
        "test/AetherHostServerActionTest.swift",
        "test/AetherHostTest.swift",
        "test/AgentToolsTest.swift",
        "test/AuthTest.swift",
        "test/BuiltinNodeTypeTest.swift",
        "test/ClientConformanceTest.swift",
        "test/ClientProtocolTest.swift",
        "test/ClientProtocolTestSupport.swift",
        "test/FastTextParityTest.swift",
        "test/FlatNodeActionsTest.swift",
        "test/FlatSceneAndReplayerTest.swift",
        "test/ForeignOriginTest.swift",
        "test/InputAndThemeTest.swift",
        "test/InteractionEventsTest.swift",
        "test/LayoutStreamTest.swift",
        "test/LazyScrollTest.swift",
        "test/LazyViewTest.swift",
        "test/LifecycleHygieneTest.swift",
        "test/LifecycleScopesTest.swift",
        "test/MacOSAppKitParityTest.swift",
        "test/McpAppHostTest.swift",
        "test/MediaSessionArbiterTest.swift",
        "test/NotificationsTest.swift",
        "test/OfflineQueueTest.swift",
        "test/PlaybackTest.swift",
        "test/RenderFastPathTest.swift",
        "test/RenderInvalidationMemoTest.swift",
        "test/RenderInvalidationRestyleTest.swift",
        "test/RenderInvalidationSubtreeTest.swift",
        "test/RenderInvalidationTest.swift",
        "test/SecurityHardeningTest.swift",
        "test/SessionIsolationTest.swift",
        "test/SseClientTest.swift",
        "test/TestLinker.swift",
        "test/CollapsingHeaderTest.swift",
        "test/SheetDetentsTest.swift",
        "test/RangeSliderTest.swift",
        "test/GesturePhysicsTest.swift",
        "test/PinchRotateSessionTest.swift",
        "test/SpringTest.swift",
        "test/TransitionsTest.swift",
        "test/WindowedRepeaterTest.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":MediaCast",
        ":aether_client_ios_sdk_lib",
        "//client/core/macos:aether_client_core_swift_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//protocol:AetherProtocol",
        "//deps/apple:AVFoundation",
        "//deps/apple:AppKit",
        "//deps/apple:Combine",
        "//deps/apple:CoreGraphics",
        "//deps/apple:Foundation",
        "//deps/apple:MediaPlayer",
        "//deps/apple:QuartzCore",
        "//deps/apple:SQLite3",
        "//deps/apple:SwiftUI",
        "//deps/apple:UniformTypeIdentifiers",
        "//deps/apple:UserNotifications",
        # WKWebView configuration checks in McpAppHostTest.
        "//deps/apple:WebKit",
        "//deps/apple:XCTest",
        "//deps/apple:SwiftProtobuf",
    ],
)

macos_unit_test(
    name = "aether_client_macos_test",
    # The whole client suite: about five minutes on a shared CI runner, past the default 300s.
    timeout = "long",
    data = [
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/agent_tools_corpus.json",
        "//conformance:testdata/client_behavior_corpus.json",
        "//conformance:testdata/lazy_scroll_plans.json",
        "//conformance:testdata/media_session_corpus.json",
        "//conformance:testdata/notifications_tap_routing_corpus.json",
        "//conformance:testdata/collapsing_header_vectors.json",
        "//conformance:testdata/sheet_detent_vectors.json",
        "//conformance:testdata/range_slider_vectors.json",
        "//conformance:testdata/gesture_vectors.json",
        "//conformance:testdata/playback_corpus.json",
        "//conformance:testdata/spring_vectors.json",
        "//conformance:testdata/transition_vectors.json",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "15.0",
    deps = [
        ":aether_client_macos_test_lib",
    ],
)

# Isolated UPB bridge link proof.
#
# Separate from `aether_client_ios_test_lib` on purpose: that target pulls in
# the legacy renderer, and a failure there would mask the only signal this
# target exists to produce -- whether the `@_silgen_name` declarations in
# `UpbNodeBridge.swift` / `UpbTree.swift` actually resolve against the Rust
# `extern "C"` symbols. `swift_library` never links, so this is the first
# build in the tree that can catch a missing or mistyped symbol.
swift_library(
    name = "aether_upb_bridge_link_test_lib",
    testonly = 1,
    srcs = [
        "test/TestLinker.swift",
        "test/UpbBridgeLinkTest.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":aether_client_ios_sdk_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//deps/apple:CoreText",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftProtobuf",
        "//deps/apple:XCTest",
        "//protocol:AetherProtocol",
    ] + select({
        "//build_defs:macos": [
            "//client/core/macos:aether_client_core_swift_lib",
            "//deps/apple:AppKit",
        ],
        "//conditions:default": [
            "//client/core/ios:aether_client_core_swift_lib",
            "//deps/apple:UIKit",
        ],
    }),
)

ios_unit_test(
    name = "aether_upb_bridge_link_test",
    data = [
        "//compilers/jsx:route_goldens_native",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [
        ":aether_upb_bridge_link_test_lib",
    ],
)

macos_unit_test(
    name = "aether_upb_bridge_link_macos_test",
    data = [
        "//compilers/jsx:route_goldens_native",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "15.0",
    deps = [
        ":aether_upb_bridge_link_test_lib",
    ],
)

# End-to-end vertical slice over the pure UPB arena path.
#
# The iOS counterpart to `//...:aether_upb_slice_test` on Android, kept in its
# own target for the same reason the link proof is: it must be able to fail on
# its own signal rather than be masked by the wider canvas suite.
swift_library(
    name = "aether_upb_slice_test_lib",
    testonly = 1,
    srcs = [
        "test/ClientProtocolTestSupport.swift",
        "test/TestLinker.swift",
        "test/UpbSliceTest.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":aether_client_ios_sdk_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//deps/apple:CoreGraphics",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftProtobuf",
        "//deps/apple:SwiftUI",
        "//deps/apple:XCTest",
        "//protocol:AetherProtocol",
    ] + select({
        "//build_defs:macos": [
            "//client/core/macos:aether_client_core_swift_lib",
            "//deps/apple:AppKit",
        ],
        "//conditions:default": [
            "//client/core/ios:aether_client_core_swift_lib",
            "//deps/apple:UIKit",
        ],
    }),
)

ios_unit_test(
    name = "aether_upb_slice_test",
    data = [
        "//compilers/jsx:route_goldens_native",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    # Hosts the SwiftUI vertical slice in a key UIWindow (`makeKeyAndVisible`), which needs
    # backboardd: standalone (`simctl spawn -s`) mode crashes in BackBoardServices.
    requires_booted_simulator = True,
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [
        ":aether_upb_slice_test_lib",
    ],
)

macos_unit_test(
    name = "aether_upb_slice_macos_test",
    data = [
        "//compilers/jsx:route_goldens_native",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "15.0",
    deps = [
        ":aether_upb_slice_test_lib",
    ],
)

# Client Render latency benchmark suite across all golden route protos: cold mount, warm route
# swap, full-tree invalidation, and a per-route component histogram.
#
# Judge render-path changes on optimized numbers. `-c opt` alone disables Swift testability,
# which `@testable import` needs, so run:
#   bazel test -c opt --features=swift.enable_testing :aether_client_render_benchmark_test
swift_library(
    name = "aether_client_render_benchmark_test_lib",
    testonly = 1,
    srcs = [
        "test/ClientRenderBenchmarkTest.swift",
        "test/GoldenRouteHarness.swift",
        "test/TestLinker.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":aether_client_ios_sdk_lib",
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftProtobuf",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:XCTest",
        "//protocol:AetherProtocol",
    ],
)

ios_unit_test(
    name = "aether_client_render_benchmark_test",
    size = "large",
    data = [
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    # GoldenRouteHarness hosts each render in a key window (`makeKeyAndVisible`), which needs
    # backboardd: in standalone (`simctl spawn -s`) mode the test crashes in BackBoardServices.
    requires_booted_simulator = True,
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [
        ":aether_client_render_benchmark_test_lib",
    ],
)

# Raster parity: RGBA fingerprints of every golden route (testdata/raster_fingerprints.json), LTR vs
# RTL, the shared text-free Visual Style Zoo golden, and flat canvas vs native tree. See the header
# of test/RenderParityTest.swift.
swift_library(
    name = "aether_render_parity_test_lib",
    testonly = 1,
    srcs = [
        "test/GoldenRouteHarness.swift",
        "test/RenderParityTest.swift",
        "test/TestLinker.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":aether_client_ios_sdk_lib",
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//deps/apple:CoreGraphics",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftProtobuf",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:XCTest",
        "//protocol:AetherProtocol",
    ],
)

ios_unit_test(
    name = "aether_render_parity_test",
    # Rasterizes every golden route and zoo case several times on the simulator, waiting up to a
    # second per render for image loads: about 320s, past the default 300s timeout.
    size = "large",
    timeout = "long",
    data = [
        "testdata/raster_fingerprints.json",
        "testdata/visual_style_zoo_ios_allowlist.json",
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/flat_canvas_render_allowlist.json",
        "//conformance:testdata/golden_routes_rgba.json",
        "//conformance:testdata/visual_style_zoo_corpus.json",
        "//conformance:testdata/visual_style_zoo_rgba.json",
        "//core:hermetic_test_fonts",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    # GoldenRouteHarness hosts each render in a key window (`makeKeyAndVisible`), which needs
    # backboardd: in standalone (`simctl spawn -s`) mode the test crashes in BackBoardServices.
    requires_booted_simulator = True,
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [
        ":aether_render_parity_test_lib",
    ],
)

# Cross-platform accessibility-tree conformance against
# conformance/testdata/a11y_conformance_corpus.json, standard tree and flat canvas. See the header of
# test/A11yConformanceTest.swift.
swift_library(
    name = "aether_a11y_conformance_test_lib",
    testonly = 1,
    srcs = [
        "test/A11yConformanceTest.swift",
        "test/GoldenRouteHarness.swift",
        "test/TestLinker.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":aether_client_ios_sdk_lib",
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftProtobuf",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:XCTest",
        "//protocol:AetherProtocol",
    ],
)

ios_unit_test(
    name = "aether_a11y_conformance_test",
    data = [
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/a11y_conformance_allowlist.json",
        "//conformance:testdata/a11y_conformance_corpus.json",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    # GoldenRouteHarness hosts each render in a key window (`makeKeyAndVisible`), which needs
    # backboardd: in standalone (`simctl spawn -s`) mode the test crashes in BackBoardServices.
    requires_booted_simulator = True,
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [
        ":aether_a11y_conformance_test_lib",
    ],
)

swift_library(
    name = "flex_layout_bounds_test_lib",
    testonly = 1,
    srcs = [
        "test/FlexLayoutBoundsTest.swift",
        "test/GoldenRouteHarness.swift",
        "test/TestLinker.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":aether_client_ios_sdk_lib",
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//deps/apple:CoreGraphics",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftProtobuf",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:XCTest",
        "//protocol:AetherProtocol",
    ],
)

ios_unit_test(
    name = "flex_layout_bounds_test",
    size = "large",
    data = [
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//conformance:testdata/fast_path_bounds_allowlist.json",
        "//conformance:testdata/flex_layout_corpus.json",
        "//conformance:testdata/mobile_layout_bounds_allowlist.json",
        "//conformance:testdata/mobile_layout_bounds_golden.json",
        "//conformance:testdata/visual_style_zoo_corpus.json",
        "//core:hermetic_test_fonts",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    # Its error-boundary and doc-shell cases mount the routes in a key window, which needs
    # backboardd: in standalone (`simctl spawn -s`) mode the test crashes in BackBoardServices.
    requires_booted_simulator = True,
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [
        ":flex_layout_bounds_test_lib",
    ],
)

swift_library(
    name = "aether_lesson_interaction_test_lib",
    testonly = 1,
    srcs = [
        "test/GoldenRouteHarness.swift",
        "test/LessonInteractionTest.swift",
        "test/TestLinker.swift",
    ],
    features = [
        "-layering_check",
        "-swift.layering_check",
        "swift.enable_v6",
        "swift.opt_uses_osize",
    ],
    tags = ["manual"],
    deps = [
        ":aether_client_ios_sdk_lib",
        "//client/core/ios:aether_client_core_swift_lib",
        "//client/ios/devtools:aether_devtools_swift_lib",
        "//deps/apple:CoreGraphics",
        "//deps/apple:Foundation",
        "//deps/apple:SwiftProtobuf",
        "//deps/apple:SwiftUI",
        "//deps/apple:UIKit",
        "//deps/apple:XCTest",
        "//protocol:AetherProtocol",
    ],
)

ios_unit_test(
    name = "aether_lesson_interaction_test",
    size = "large",
    data = [
        "//apps/aetherux:corpus_sources",
        "//compilers/jsx:route_goldens",
        "//compilers/jsx:route_goldens_native",
        "//core:hermetic_test_fonts",
        "//core:test/search_dashboard.pb",
    ],
    env = {
        "AETHER_BYPASS_VERSION_CHECK": "1",
    },
    minimum_os_version = "18.0",
    # LessonInteractionTest hosts each lesson in a key window (`makeKeyAndVisible`), which needs
    # backboardd: in standalone (`simctl spawn -s`) mode the test crashes in BackBoardServices.
    requires_booted_simulator = True,
    runner = "//deps/platform:ios_test_runner",
    tags = ["ios"],
    deps = [
        ":aether_lesson_interaction_test_lib",
    ],
)

filegroup(
    name = "storage_provider_src",
    srcs = ["sdk/StorageProvider.swift"],
    visibility = ["//:__subpackages__"],
)

filegroup(
    name = "apple_storage_provider_src",
    srcs = [":storage_provider_src"],
    visibility = ["//:__subpackages__"],
)

# Fails when an SDK source compares `custom_type` against a string literal: built-ins dispatch on
# the node type, and `custom_type` is only looked up in the host's registrations.
py_test(
    name = "custom_type_lint_test",
    srcs = ["test/custom_type_lint_test.py"],
    data = glob(["sdk/**/*.swift"]),
    deps = ["//deps/python:absltest"],
)
