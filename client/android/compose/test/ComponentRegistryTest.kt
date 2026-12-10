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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux

import org.junit.runner.RunWith
import org.junit.runners.Suite

/**
 * Phase 3B typed-field parity tests for the `ComponentRegistry` builders. Every node is pushed
 * through the real arena (`applySerializedLayout`) and rendered with `RenderComposeNode`, so the
 * assertions exercise exactly the code path production uses.
 *
 * This runs every ComponentRegistry suite as one test class, so the BUILD target
 * (`aether_component_registry_test`) keeps naming `com.google.aetherux.ComponentRegistryTest`.
 */
@RunWith(Suite::class)
@Suite.SuiteClasses(
  ComponentRegistryBuilderTest::class,
  ComponentRegistryActionAndLazyViewTest::class,
  ComponentRegistryMediaAndScrollTest::class,
  ComponentRegistryScrollLinkTest::class,
  ComponentRegistryFlatHostTest::class,
  ComponentRegistryLazyScrollTest::class,
  ComponentRegistryCustomComponentTest::class,
  ComponentRegistryBuiltInNodeTypeTest::class,
  FormExtrasTest::class,
)
class ComponentRegistryTest
