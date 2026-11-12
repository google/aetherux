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

package com.google.aetherux.bench.driver

import androidx.test.runner.AndroidJUnitRunner

/**
 * Plain [AndroidJUnitRunner]; only the name matters.
 *
 * The benchmark APKs installed next to the driver (`support_apps`) also declare an
 * `AndroidJUnitRunner` instrumentation, and the Bazel test launcher (UTP) runs the first supported
 * instrumentation it finds, ranked by class name: `.Google3InstrumentationTestRunner` (relative to
 * the APK package) ranks above `AndroidJUnitRunner`, so this name makes the launcher pick the
 * driver instead of a benchmark app.
 */
class Google3InstrumentationTestRunner : AndroidJUnitRunner()
