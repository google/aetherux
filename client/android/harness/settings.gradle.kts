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

pluginManagement {
  repositories {
    google()
    mavenCentral()
    gradlePluginPortal()
  }
}

dependencyResolutionManagement {
  repositoriesMode.set(RepositoriesMode.PREFER_SETTINGS)
  repositories {
    google()
    mavenCentral()
    // Repositories the app's native view packages need (`android.maven_repositories`).
    file("app/native_views.repositories")
      .takeIf { it.exists() }
      ?.readLines()
      ?.map { it.trim() }
      ?.filter { it.isNotEmpty() }
      ?.forEach { url -> maven(url) }
  }
}

rootProject.name = "aether_app"

include(":app")

include(":client_android_sdk")

val aetherRoot = System.getenv("AETHER_ROOT") ?: "../../../.."

project(":client_android_sdk").projectDir = file("$aetherRoot/client/android/compose/sdk")
