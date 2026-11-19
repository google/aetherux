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

val threeLiveMobileRoot =
  sequenceOf(
      providers.gradleProperty("threeLiveAndroidDir").orNull,
      System.getenv("THREE_LIVE_ANDROID_DIR"),
    )
    .filterNotNull()
    .map { file(it) }
    .firstOrNull {
      it.resolve("android-runtime/build.gradle.kts").exists() ||
        it.resolve("android/build.gradle.kts").exists()
    }

if (threeLiveMobileRoot != null) {
  val hasRuntime = threeLiveMobileRoot.resolve("android-runtime/build.gradle.kts").exists()
  val hasKernels = threeLiveMobileRoot.resolve("android-kernels/build.gradle.kts").exists()
  val hasCompiler = threeLiveMobileRoot.resolve("android/build.gradle.kts").exists()
  val hasFilament = threeLiveMobileRoot.resolve("android-filament/build.gradle.kts").exists()
  if (hasRuntime) {
    include(":mobile:android-runtime")
    project(":mobile:android-runtime").projectDir = threeLiveMobileRoot.resolve("android-runtime")
  }
  if (hasKernels) {
    include(":mobile:android-kernels")
    project(":mobile:android-kernels").projectDir = threeLiveMobileRoot.resolve("android-kernels")
  }
  if (hasCompiler) {
    include(":mobile:android")
    project(":mobile:android").projectDir = threeLiveMobileRoot.resolve("android")
  }
  if (hasFilament) {
    include(":mobile:android-filament")
    project(":mobile:android-filament").projectDir = threeLiveMobileRoot.resolve("android-filament")
  }
  gradle.allprojects {
    configurations.all {
      resolutionStrategy.dependencySubstitution {
        if (hasRuntime) {
          substitute(module("com.github.google.three-live:runtime"))
            .using(project(":mobile:android-runtime"))
        }
        if (hasKernels) {
          substitute(module("com.github.google.three-live:kernels"))
            .using(project(":mobile:android-kernels"))
        }
        if (hasCompiler) {
          substitute(module("com.github.google.three-live:compiler"))
            .using(project(":mobile:android"))
        }
        if (hasFilament) {
          substitute(module("com.github.google.three-live:filament"))
            .using(project(":mobile:android-filament"))
        }
      }
    }
  }
}
