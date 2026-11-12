// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

@file:Suppress("PackageName")

package com.google.aetherux

import org.junit.runner.RunWith
import org.junit.runners.Suite

/**
 * Every `UiViewportCanvas` suite, run as one test class so the BUILD targets
 * (`aether_client_android_test`, `aether_client_android_flat_canvas_test`) keep naming
 * `com.google.aetherux.UiViewportCanvasTest`.
 */
@RunWith(Suite::class)
@Suite.SuiteClasses(
  UiViewportCanvasCommandTest::class,
  UiViewportCanvasActionPolicyTest::class,
  UiViewportCanvasTextAndSnapshotTest::class,
  UiViewportCanvasTypedFieldTest::class,
  UiViewportCanvasServerActionTest::class,
  UiViewportCanvasPlatformTest::class,
  UiViewportCanvasLayoutParityTest::class,
  UiViewportCanvasLocaleTest::class,
  LifecycleScopesTest::class,
  McpAppHostTest::class,
  AuthTest::class,
  OfflineQueueTest::class,
  LayoutStreamTest::class,
)
class UiViewportCanvasTest
