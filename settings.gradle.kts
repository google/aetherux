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

// settings.gradle.kts
pluginManagement {
  repositories {
    google()
    mavenCentral()
    gradlePluginPortal()
  }
}

// The app's harness: `bin/aether build --platform=android` sets AETHER_ANDROID_APP_DIR to the
// harness it prebuilt for the app being built; without it, the in-tree demo app's harness.
val appDir =
  System.getenv("AETHER_ANDROID_APP_DIR")
    ?: "${System.getenv("AETHER_OUT_ROOT") ?: "bazel-bin"}/apps/aetherux/android/app"

dependencyResolutionManagement {
  repositoriesMode.set(RepositoriesMode.PREFER_SETTINGS)
  repositories {
    google()
    mavenCentral()
    // Repositories the app's native view packages need (`android.maven_repositories`).
    file("$appDir/native_views.repositories")
      .takeIf { it.exists() }
      ?.readLines()
      ?.map { it.trim() }
      ?.filter { it.isNotEmpty() }
      ?.forEach { url -> maven(url) }
  }
}

rootProject.name = "aether_ux"

include(":client_android_sdk")

if (file("client/android/compose/sdk").exists()) {
  project(":client_android_sdk").projectDir = file("client/android/compose/sdk")
} else if (file("client/android").exists()) {
  project(":client_android_sdk").projectDir = file("client/android")
}

include(":app")

project(":app").projectDir = file(appDir)

// Native view packages' Maven modules built from a local engine checkout
// (`android.maven_local`, `native_views.substitutions`: `group:artifact=<dir>`).
val nativeViewSubstitutions =
  file("$appDir/native_views.substitutions")
    .takeIf { it.exists() }
    ?.readLines()
    ?.map { it.trim() }
    ?.filter { it.isNotEmpty() && it.contains('=') }
    ?.map { it.substringBefore('=') to file(it.substringAfter('=')) }
    ?.filter { (_, dir) -> dir.resolve("build.gradle.kts").exists() }
    .orEmpty()

// `:<checkout dir>:<project dir>` (`:mobile:android-runtime`), the paths the
// engine's own projects use for one another.
fun nativeViewProjectPath(dir: File) = ":${dir.parentFile.name}:${dir.name}"

for ((_, dir) in nativeViewSubstitutions) {
  val path = nativeViewProjectPath(dir)
  include(path)
  project(path).projectDir = dir
}

if (nativeViewSubstitutions.isNotEmpty()) {
  gradle.allprojects {
    configurations.all {
      resolutionStrategy.dependencySubstitution {
        for ((module, dir) in nativeViewSubstitutions) {
          substitute(module(module)).using(project(nativeViewProjectPath(dir)))
        }
      }
    }
  }
}
