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

// build.gradle.kts
plugins {
  // Standard Kotlin Multiplatform & Android plugin versions for KMP shared structures. Kotlin
  // matches the Bazel build's (rules_kotlin's compiler); the Compose compiler plugin is versioned
  // with Kotlin.
  kotlin("multiplatform") version "2.4.21" apply false
  kotlin("plugin.serialization") version "2.4.21" apply false
  kotlin("plugin.compose") version "2.4.21" apply false
  id("com.android.library") version "8.13.2" apply false
  id("com.android.application") version "8.13.2" apply false
}

tasks.register("clean", Delete::class) { delete(rootProject.buildDir) }
